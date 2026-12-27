//! The employee's own check-in / check-out (card T-0242 slice 2, migration 0079): the punch itself, the status the
//! punch screen reads, the privacy notice acknowledgement and HR's read of a kept position.
//!
//! A self-punch is decided in this order; the first rule that fails answers a refusal (422 with a code) and stores
//! nothing:
//!
//! 1. the channel is the **session's** client kind (T-0245), never the client's: a body `channel` that differs is
//!    CHANNEL_NOT_ALLOWED;
//! 2. the position's bounds (degrees as text, accuracy 1–10 000 m), before any database call: INVALID_POSITION;
//! 3. the punch lands on the caller's own employee (`time.punch.self`; a member with no employee: 404);
//! 4. the `Idempotency-Key` of this employee: the same key with the same request answers the first punch again, with
//!    another request IDEMPOTENCY_KEY_REUSED (the key of another employee is simply another key);
//! 5. the company switch `time.self_punch.enabled` (off by default: SELF_PUNCH_OFF);
//! 6. his location policy: BLOCKED, then its channels; for a phone (`MOBILE`) punch, when the company's device binding
//!    mode is not OFF, the phone must be his bound one ([`crate::devices`], slice 3): DEVICE_NOT_BOUND /
//!    DEVICE_BOUND_TO_OTHER. The bound phone is written on the punch (`device_id`);
//! 7. the privacy notice in its current version (PRIVACY_NOTICE_REQUIRED; no position is used before it);
//! 8. a position is required, read at most 120 s before (or 30 s after) the server's clock: STALE_POSITION;
//! 9. the place decision of [`crate::punch_location::decide`].
//!
//! The instant of a punch is the database clock (`now()` of the transaction), never a client value; the client's
//! `captured_at` only refuses a stale position and is not stored. A punch inside a fence keeps no coordinates; one
//! outside (or flagged) keeps them rounded to 4 decimals (about 11 m) in `time_punch_positions` when the policy's
//! `keep_outside_position` is true, until `purge_after` = the punch's Saudi day + the retention setting, never more
//! than 180 days after the Saudi day it was written (CHECK of migration 0078). Coordinates never go to the audit log,
//! logs or error answers; the audit event of a punch carries ids, verdict and flags only.

use std::fmt;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode, Timestamp};
use people::directory::EmployeeFacts;
use people::fences::GeoPoint;
use privacy::acks::NoticeChannel;
use privacy::notice::{self, SelfPunchValues};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::compute::PunchDirection;
use crate::devices::{DeviceCheck, DeviceVerdict};
use crate::punch_location::overrides::{AllowedPunchLocation, resolve_for};
use crate::punch_location::{
    Decision, LocationVerdict, Places, PunchChannel, PunchFlag, PunchLocationMode,
    PunchLocationRules, PunchRefusal, ReportedPosition, decide, places_for, shift_place,
};
use crate::punches::{PunchPlace, PunchRecord, PunchSource, punch_columns, to_punch};
use crate::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use crate::zones::LocationZones;
use crate::{
    Attendance, POSITION_READ, PUNCH_SELF, employee_target, field_error, invalid, query_failed,
    require_on_employee,
};

/// Audit action of an accepted self-punch (ids, verdict and flags only).
pub const SELF_PUNCH: Action = Action::new("time.punch.self");
/// Audit action of every read of a kept position (actor, punch, employee; never the coordinates).
pub const POSITION_VIEWED: Action = Action::new("time.punch.position.viewed");
/// A position read longer ago than this is stale.
pub const MAX_POSITION_AGE_SECONDS: i64 = 120;
/// A position may be at most this far ahead of the server's clock (device clock skew).
pub const MAX_POSITION_AHEAD_SECONDS: i64 = 30;
/// The worst accuracy a request may report at all, metres (the company gate is 20–500).
pub const MAX_REPORTED_ACCURACY_M: i32 = 10_000;
/// Kept positions are rounded to this many decimals (about 11 m).
pub const POSITION_DECIMALS: i32 = 4;

// --- shapes -------------------------------------------------------------------------------------------

/// The position the device read at the tap. Its `Debug` never prints the coordinates.
#[derive(Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SelfPunchPositionInput {
    /// WGS84 degrees as text (-90..90), e.g. "24.713612"; more than 6 decimals are rounded.
    pub latitude: String,
    /// WGS84 degrees as text (-180..180).
    pub longitude: String,
    /// The accuracy the device reported, whole metres rounded up, 1–10 000.
    pub accuracy_m: i32,
    /// When the device read the position: at most 120 s before the server's clock and 30 s after it. Not stored.
    pub captured_at: Timestamp,
    /// The phone said the position is mocked (Android only; the browser never sends it).
    #[serde(default)]
    pub mocked: Option<bool>,
}

impl fmt::Debug for SelfPunchPositionInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelfPunchPositionInput")
            .field("latitude", &"<redacted>")
            .field("longitude", &"<redacted>")
            .field("accuracy_m", &self.accuracy_m)
            .finish_non_exhaustive()
    }
}

/// One check-in or check-out of the caller himself. No employee, instant, verdict or place: the server decides them.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SelfPunchInput {
    pub direction: PunchDirection,
    /// Must equal the session's client kind (WEB for the browser); it is a check, never the source of the channel.
    pub channel: PunchChannel,
    /// Required: without it the punch is refused POSITION_REQUIRED.
    #[serde(default)]
    pub position: Option<SelfPunchPositionInput>,
}

/// One punch as the employee sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SelfPunch {
    pub id: Uuid,
    /// The server's clock when the punch was received.
    pub punched_at: Timestamp,
    pub direction: PunchDirection,
    pub source: PunchSource,
    pub verdict: LocationVerdict,
    /// The fenced location the punch was inside; null when outside or not checked.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub location: Option<PunchPlace>,
    /// Metres to the matched fence, or to the nearest one when outside; null when no fence exists.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub distance_m: Option<i32>,
    pub flags: Vec<PunchFlag>,
}

impl From<PunchRecord> for SelfPunch {
    fn from(record: PunchRecord) -> Self {
        SelfPunch {
            id: record.id,
            punched_at: record.punched_at,
            direction: record.direction,
            source: record.source,
            verdict: record.verdict,
            location: record.location,
            distance_m: record.distance_m,
            flags: record.flags,
        }
    }
}

/// The answer of an accepted self-punch (also of a replay with the same `Idempotency-Key`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SelfPunchCreated {
    pub punch: SelfPunch,
}

/// Why a self-punch was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SelfPunchRefusalCode {
    /// The company has not switched self-punch on.
    SelfPunchOff,
    /// His location policy is BLOCKED.
    SelfPunchBlocked,
    /// The session's channel is not one of his policy's channels, the body's channel is not the session's, or a phone
    /// punch before device binding exists.
    ChannelNotAllowed,
    /// The current version of the privacy notice was not acknowledged.
    PrivacyNoticeRequired,
    PositionRequired,
    InvalidPosition,
    LowAccuracy,
    StalePosition,
    MockedPosition,
    OutsideFence,
    NoPlaceToday,
    NoFencedLocation,
    /// Device binding (slice 3).
    DeviceNotBound,
    /// Device binding (slice 3).
    DeviceBoundToOther,
    /// The same `Idempotency-Key` with a different request.
    IdempotencyKeyReused,
}

impl SelfPunchRefusalCode {
    /// A fixed English sentence for developers; never a value of the request.
    pub const fn message(self) -> &'static str {
        match self {
            SelfPunchRefusalCode::SelfPunchOff => {
                "Self check-in is not switched on for this company."
            }
            SelfPunchRefusalCode::SelfPunchBlocked => {
                "Your location policy does not allow self check-in."
            }
            SelfPunchRefusalCode::ChannelNotAllowed => {
                "Self check-in is not allowed through this channel."
            }
            SelfPunchRefusalCode::PrivacyNoticeRequired => {
                "Read and acknowledge the current privacy notice first."
            }
            SelfPunchRefusalCode::PositionRequired => "A position is required for self check-in.",
            SelfPunchRefusalCode::InvalidPosition => "The position is not valid.",
            SelfPunchRefusalCode::LowAccuracy => {
                "The position is not accurate enough. Move to an open place and try again."
            }
            SelfPunchRefusalCode::StalePosition => "The position is too old. Try again.",
            SelfPunchRefusalCode::MockedPosition => "The device reported a mocked position.",
            SelfPunchRefusalCode::OutsideFence => "You are outside the places your policy allows.",
            SelfPunchRefusalCode::NoPlaceToday => "You have no work place today.",
            SelfPunchRefusalCode::NoFencedLocation => "No allowed place has a fence yet.",
            SelfPunchRefusalCode::DeviceNotBound => "This device is not bound to you.",
            SelfPunchRefusalCode::DeviceBoundToOther => "This device is linked to another account.",
            SelfPunchRefusalCode::IdempotencyKeyReused => {
                "This Idempotency-Key was used for another request. Try again."
            }
        }
    }

    const fn of(refusal: PunchRefusal) -> Self {
        match refusal {
            PunchRefusal::SelfPunchBlocked => SelfPunchRefusalCode::SelfPunchBlocked,
            PunchRefusal::ChannelNotAllowed => SelfPunchRefusalCode::ChannelNotAllowed,
            PunchRefusal::PositionRequired => SelfPunchRefusalCode::PositionRequired,
            PunchRefusal::LowAccuracy => SelfPunchRefusalCode::LowAccuracy,
            PunchRefusal::MockedPosition => SelfPunchRefusalCode::MockedPosition,
            PunchRefusal::OutsideFence => SelfPunchRefusalCode::OutsideFence,
            PunchRefusal::NoPlaceToday => SelfPunchRefusalCode::NoPlaceToday,
            PunchRefusal::NoFencedLocation => SelfPunchRefusalCode::NoFencedLocation,
        }
    }
}

/// The nearest place his policy allows, of an OUTSIDE_FENCE refusal: a name and a distance, never coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NearestPunchPlace {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    pub distance_m: i32,
}

/// The 422 answer of a refused self-punch. Nothing was stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SelfPunchRefused {
    pub code: SelfPunchRefusalCode,
    /// Developer-facing English text; the UI translates `code`.
    pub message: String,
    /// OUTSIDE_FENCE only: the nearest place among those his policy allows.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub nearest: Option<NearestPunchPlace>,
}

impl SelfPunchRefused {
    fn new(code: SelfPunchRefusalCode) -> Self {
        SelfPunchRefused {
            code,
            message: code.message().to_owned(),
            nearest: None,
        }
    }
}

/// What a self-punch request did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelfPunchOutcome {
    Recorded(SelfPunchCreated),
    Refused(SelfPunchRefused),
}

fn refused(code: SelfPunchRefusalCode) -> SelfPunchOutcome {
    SelfPunchOutcome::Refused(SelfPunchRefused::new(code))
}

/// His location policy as the punch screen shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchStatusPolicy {
    /// Null for the built-in policy (the company has no location policy covering him).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name: Option<String>,
    pub mode: PunchLocationMode,
    pub channels: Vec<PunchChannel>,
}

/// The privacy notice of the self-punch, with the company's values (the screen builds the notice from these, never
/// from hard-coded values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchNotice {
    /// He acknowledged this version; false = show the notice before the next punch.
    pub acknowledged: bool,
    /// The version to send back with the acknowledgement.
    pub version: String,
    /// Days the coordinates of a punch outside every fence are kept (company setting, 30–180).
    pub retention_days: i32,
    /// His policy keeps those coordinates; false shows the "none kept" line instead.
    pub keeps_outside_position: bool,
    /// The company's display names; empty when the company has not set them.
    pub company_name_ar: String,
    pub company_name_en: String,
    /// `privacy.contact`; null when not set.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub privacy_contact: Option<String>,
    /// `privacy.dpo_contact`; null hides the DPO line.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub dpo_contact: Option<String>,
}

/// Everything the punch screen needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchStatus {
    /// The company switched self-punch on.
    pub enabled: bool,
    pub policy: PunchStatusPolicy,
    /// The channel of this session (from the sign-in client): the screen hides the button when it is not one of the
    /// policy's channels.
    pub session_channel: PunchChannel,
    /// IN when his last punch of today is OUT or there is none; he may still choose the other direction.
    pub next_direction: PunchDirection,
    /// His punches of today (his own day: the Saudi one, or his work location's zone), oldest first, from every source.
    pub today: Vec<SelfPunch>,
    /// The fences he may punch at (company data). Empty for BLOCKED.
    pub allowed_locations: Vec<AllowedPunchLocation>,
    pub notice: PunchNotice,
}

/// "I have read this" for the self-punch notice. NOT consent: it cannot be withdrawn.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PunchNoticeAckInput {
    /// The `notice.version` that was shown.
    pub version: String,
    /// Must equal the session's channel.
    pub channel: PunchChannel,
}

/// The kept coordinates of one punch (rounded to 4 decimals).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchPosition {
    pub punch_id: Uuid,
    /// WGS84 degrees as text, 4 decimals (about 11 m).
    pub latitude: String,
    pub longitude: String,
    /// The accuracy the device reported, metres.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accuracy_m: Option<i32>,
}

// --- helpers ------------------------------------------------------------------------------------------

const fn channel_code(channel: PunchChannel) -> &'static str {
    match channel {
        PunchChannel::Web => "WEB",
        PunchChannel::Mobile => "MOBILE",
    }
}

const fn notice_channel(channel: PunchChannel) -> NoticeChannel {
    match channel {
        PunchChannel::Web => NoticeChannel::Web,
        PunchChannel::Mobile => NoticeChannel::Mobile,
    }
}

const fn source_of(channel: PunchChannel) -> PunchSource {
    match channel {
        PunchChannel::Web => PunchSource::SelfWeb,
        PunchChannel::Mobile => PunchSource::SelfMobile,
    }
}

/// The checked position, or `None` when its bounds are wrong (INVALID_POSITION). No database call.
fn reported(position: &SelfPunchPositionInput) -> Option<ReportedPosition> {
    let point = GeoPoint::parse(&position.latitude, &position.longitude, "").ok()?;
    if !(1..=MAX_REPORTED_ACCURACY_M).contains(&position.accuracy_m) {
        return None;
    }
    Some(ReportedPosition {
        point,
        accuracy_m: position.accuracy_m,
        mocked: position.mocked == Some(true),
    })
}

/// The request as the idempotency check compares it: everything but the coordinates (a hash of them would keep a
/// trace of an inside punch's position). A retry of one tap sends the same reading instant; another tap does not.
fn request_text(input: &SelfPunchInput) -> String {
    let position = input.position.as_ref().map_or_else(
        || "none".to_owned(),
        |p| {
            format!(
                "{}|{}|{}",
                p.captured_at.as_datetime().timestamp_micros(),
                p.accuracy_m,
                p.mocked == Some(true)
            )
        },
    );
    format!(
        "{}|{}|{}",
        input.direction.db_value(),
        channel_code(input.channel),
        position
    )
}

/// The database clock of the transaction: `now()` stays the same for its whole life, so it is the punch's instant.
async fn database_now(tx: &mut TenantTx) -> Result<DateTime<Utc>, AppError> {
    sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read the database clock"))
}

/// The caller's own employee with `time.punch.self` on him: 403 without the right, 404 when not linked.
async fn own_employee(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<EmployeeFacts, AppError> {
    caller.grants(tx, PUNCH_SELF).await?;
    let employee = people::directory::employee_of_membership(tx, caller.principal.membership_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(tx, caller, PUNCH_SELF, employee).await
}

async fn places_of(
    tx: &mut TenantTx,
    rules: &PunchLocationRules,
    employee: &EmployeeFacts,
    now: DateTime<Utc>,
) -> Result<Places, AppError> {
    let place = if rules.mode == PunchLocationMode::Schedule {
        let zones = LocationZones::of(tx, &[employee.id]).await?;
        shift_place(tx, employee, zones.local_date(employee.id, now)).await?
    } else {
        None
    };
    places_for(tx, rules, employee.id, place).await
}

fn allowed_locations(places: &Places) -> Vec<AllowedPunchLocation> {
    places
        .allowed
        .iter()
        .map(|(fence, side)| AllowedPunchLocation {
            id: fence.id,
            name_ar: fence.name_ar.clone(),
            name_en: fence.name_en.clone(),
            side: *side,
            latitude: fence.centre.latitude_text(),
            longitude: fence.centre.longitude_text(),
            radius_m: fence.radius_m,
        })
        .collect()
}

/// The self-punch notice of `employee` with the company's current values.
async fn notice_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
    rules: &PunchLocationRules,
) -> Result<PunchNotice, AppError> {
    let (company_name_ar, company_name_en) = tenancy::settings::company_display_names(tx).await?;
    let contacts = tenancy::settings::privacy_contacts(tx).await?;
    let retention_days = tenancy::settings::punch_position_retention_days(tx).await?;
    let values = SelfPunchValues {
        company_name_ar: company_name_ar.clone(),
        company_name_en: company_name_en.clone(),
        privacy_contact: contacts.contact.clone().unwrap_or_default(),
        dpo_contact: contacts.dpo_contact.clone(),
        retention_days,
        keeps_outside_position: rules.keep_outside_position,
    };
    let version = notice::self_punch_version(&values);
    let acknowledged =
        privacy::acks::acknowledged(tx, employee_id, notice::SELF_PUNCH, &version).await?;
    Ok(PunchNotice {
        acknowledged,
        version,
        retention_days: i32::from(retention_days),
        keeps_outside_position: rules.keep_outside_position,
        company_name_ar,
        company_name_en,
        privacy_contact: contacts.contact,
        dpo_contact: contacts.dpo_contact,
    })
}

/// The punch of `employee` sent with `key`, and whether it was sent with the same request.
const BY_KEY: &str = concat!(
    "SELECT ",
    punch_columns!(),
    ", p.request_hash = sha256(convert_to($3, 'UTF8')) AS same_request \
     FROM time_punches p LEFT JOIN work_locations l ON l.tenant_id = p.tenant_id AND l.id = p.work_location_id \
     WHERE p.tenant_id = $1 AND p.employee_id = $2 AND p.idempotency_key = $4"
);

async fn earlier(
    tx: &mut TenantTx,
    employee_id: Uuid,
    key: Uuid,
    request: &str,
) -> Result<Option<SelfPunchOutcome>, AppError> {
    let row = sqlx::query(BY_KEY)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(request)
        .bind(key)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read a self-punch by its key"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let same: Option<bool> = row
        .try_get("same_request")
        .map_err(query_failed("read a self-punch by its key"))?;
    if same != Some(true) {
        return Ok(Some(refused(SelfPunchRefusalCode::IdempotencyKeyReused)));
    }
    let record = to_punch(&row).map_err(query_failed("read a self-punch by its key"))?;
    Ok(Some(SelfPunchOutcome::Recorded(SelfPunchCreated {
        punch: record.into(),
    })))
}

const INSERT: &str = "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, \
     recorded_by_membership_id, work_location_id, location_verdict, distance_m, accuracy_m, flags, idempotency_key, \
     request_hash, device_id) \
     VALUES ($1, $2, now(), $3, $4, $5, $6, $7, $8, $9, $10, $11, sha256(convert_to($12, 'UTF8')), $13) \
     ON CONFLICT DO NOTHING RETURNING id, punched_at";

/// Rounded to 4 decimals by the database (half away from zero); `purge_after` = the punch's Saudi day + the retention
/// days, but never later than 180 days after today's Saudi day (the row's `created_at`, CHECK of migration 0078).
const KEEP_POSITION: &str = "INSERT INTO time_punch_positions (tenant_id, punch_id, latitude, longitude, purge_after) \
     SELECT $1, p.id, round($3::numeric, 4), round($4::numeric, 4), \
       LEAST((p.punched_at AT TIME ZONE 'Asia/Riyadh')::date + $5::int, \
             (now() AT TIME ZONE 'Asia/Riyadh')::date + 180) \
     FROM time_punches p WHERE p.tenant_id = $1 AND p.id = $2";

/// The accepted punch's facts, written in one row.
struct Accepted {
    verdict: LocationVerdict,
    work_location_id: Option<Uuid>,
    distance_m: Option<i32>,
    flags: Vec<PunchFlag>,
    keep_position: bool,
}

// --- services -----------------------------------------------------------------------------------------

/// `POST /v1/me/punches`. `session` = the channel of the caller's session (from its client kind); `device` = what the
/// device gate found for this request ([`DeviceCheck::WEB`] for a browser); `key` = the request's `Idempotency-Key`.
/// Needs `time.punch.self` (403); a member with no employee: 404. A refusal answers [`SelfPunchOutcome::Refused`] and
/// stores nothing; an accepted punch is audited (ids, verdict, flags).
pub async fn punch(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (session, device): (PunchChannel, DeviceCheck),
    key: Uuid,
    input: &SelfPunchInput,
) -> Result<SelfPunchOutcome, AppError> {
    // (1) The session decides the channel (security F1).
    if input.channel != session {
        return Ok(refused(SelfPunchRefusalCode::ChannelNotAllowed));
    }
    // (2) Bounds before any database call.
    let position = match &input.position {
        Some(given) => match reported(given) {
            Some(checked) => Some((checked, given.captured_at.as_datetime())),
            None => return Ok(refused(SelfPunchRefusalCode::InvalidPosition)),
        },
        None => None,
    };
    let request = request_text(input);

    // (3) His own employee.
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller).await?;
    let now = database_now(&mut tx).await?;
    // (4) A key already used by him.
    if let Some(outcome) = earlier(&mut tx, employee.id, key, &request).await? {
        return Ok(outcome);
    }
    // (5) The company switch.
    let settings = tenancy::settings::self_punch_settings(&mut tx).await?;
    if !settings.enabled {
        return Ok(refused(SelfPunchRefusalCode::SelfPunchOff));
    }
    // (6) His policy.
    let rules = resolve_for(&mut tx, &employee, module.today()).await?.rules;
    if rules.mode == PunchLocationMode::Blocked {
        return Ok(refused(SelfPunchRefusalCode::SelfPunchBlocked));
    }
    if !rules.channels.contains(&session) {
        return Ok(refused(SelfPunchRefusalCode::ChannelNotAllowed));
    }
    // A phone punch needs his bound phone while the company binds phones (security F2: the session decides, never the
    // header). A browser is never bound.
    let device_id = match (session, device.verdict) {
        (PunchChannel::Web, _) | (PunchChannel::Mobile, DeviceVerdict::NotApplicable) => None,
        // The gate decided in its own transaction: re-read the phone here, under a row lock, so a phone released or
        // replaced since then is never written on the punch (hardening s639-3 / d0080-1).
        (PunchChannel::Mobile, DeviceVerdict::Bound { device_id }) => {
            if !crate::devices::gate::still_active(&mut tx, device_id, employee.id).await? {
                return Ok(refused(SelfPunchRefusalCode::DeviceNotBound));
            }
            Some(device_id)
        }
        (PunchChannel::Mobile, DeviceVerdict::NotBound) => {
            return Ok(refused(SelfPunchRefusalCode::DeviceNotBound));
        }
        (PunchChannel::Mobile, DeviceVerdict::BoundToOther) => {
            return Ok(refused(SelfPunchRefusalCode::DeviceBoundToOther));
        }
    };
    // (7) The notice before any position is used.
    if !notice_of(&mut tx, employee.id, &rules).await?.acknowledged {
        return Ok(refused(SelfPunchRefusalCode::PrivacyNoticeRequired));
    }
    // (8) A fresh position.
    let Some((reading, captured_at)) = position else {
        return Ok(refused(SelfPunchRefusalCode::PositionRequired));
    };
    if now - captured_at > Duration::seconds(MAX_POSITION_AGE_SECONDS)
        || captured_at - now > Duration::seconds(MAX_POSITION_AHEAD_SECONDS)
    {
        return Ok(refused(SelfPunchRefusalCode::StalePosition));
    }
    // (9) The place.
    let places = places_of(&mut tx, &rules, &employee, now).await?;
    let accepted = match decide(
        &rules,
        session,
        input.direction,
        Some(&reading),
        &places,
        settings.max_accuracy_m,
    ) {
        Decision::Refused { refusal, nearest } => {
            let nearest = nearest.and_then(|near| {
                places
                    .allowed
                    .iter()
                    .find(|(fence, _)| fence.id == near.work_location_id)
                    .map(|(fence, _)| NearestPunchPlace {
                        id: fence.id,
                        name_ar: fence.name_ar.clone(),
                        name_en: fence.name_en.clone(),
                        distance_m: near.distance_m,
                    })
            });
            return Ok(SelfPunchOutcome::Refused(SelfPunchRefused {
                nearest,
                ..SelfPunchRefused::new(SelfPunchRefusalCode::of(refusal))
            }));
        }
        Decision::Accepted {
            verdict,
            work_location_id,
            distance_m,
            flags,
            keep_position,
        } => Accepted {
            verdict,
            work_location_id,
            distance_m,
            flags,
            keep_position,
        },
    };

    let source = source_of(session);
    let flags: Vec<&str> = accepted.flags.iter().map(|flag| flag.db_value()).collect();
    let written: Option<(Uuid, DateTime<Utc>)> = sqlx::query_as(INSERT)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee.id)
        .bind(input.direction.db_value())
        .bind(source.db_value())
        .bind(caller.principal.membership_id)
        .bind(accepted.work_location_id)
        .bind(accepted.verdict.db_value())
        .bind(accepted.distance_m)
        .bind(reading.accuracy_m)
        .bind(&flags)
        .bind(key)
        .bind(&request)
        .bind(device_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("insert self-punch"))?;
    let Some((id, punched_at)) = written else {
        // A parallel request with the same key won the insert: answer as it did.
        if let Some(outcome) = earlier(&mut tx, employee.id, key, &request).await? {
            return Ok(outcome);
        }
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "This punch is already recorded.".to_owned(),
            details: vec![field_error("direction", "DUPLICATE")],
        });
    };
    let position_kept = accepted.keep_position && rules.keep_outside_position;
    if position_kept {
        let retention = tenancy::settings::punch_position_retention_days(&mut tx).await?;
        sqlx::query(KEEP_POSITION)
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .bind(reading.point.latitude_text())
            .bind(reading.point.longitude_text())
            .bind(i32::from(retention))
            .execute(&mut *tx)
            .await
            .map_err(query_failed("keep a self-punch position"))?;
        // The company's purge job (slice 4, security s632-4) exists from its first kept position on.
        crate::retention::ensure_schedule(&mut tx, now).await?;
    }
    let zones = LocationZones::of(&mut tx, &[employee.id]).await?;
    let day = zones.local_date(employee.id, punched_at);
    fact_changed(
        module.calendar.as_ref(),
        &mut tx,
        &[FactDays::of_punch(employee.id, day)],
        SheetDifferenceCause::Punch,
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SELF_PUNCH,
            entity_type: "time_punch",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee.id,
                "direction": input.direction.db_value(),
                "source": source.db_value(),
                "verdict": accepted.verdict.db_value(),
                "work_location_id": accepted.work_location_id,
                "flags": flags,
                "position_kept": position_kept,
                "device_id": device_id,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    let location = accepted.work_location_id.and_then(|place| {
        places
            .all
            .iter()
            .find(|fence| fence.id == place)
            .map(|fence| PunchPlace {
                id: fence.id,
                name_ar: fence.name_ar.clone(),
                name_en: fence.name_en.clone(),
            })
    });
    Ok(SelfPunchOutcome::Recorded(SelfPunchCreated {
        punch: SelfPunch {
            id,
            punched_at: Timestamp::from_datetime(punched_at),
            direction: input.direction,
            source,
            verdict: accepted.verdict,
            location,
            distance_m: accepted.distance_m,
            flags: accepted.flags,
        },
    }))
}

const TODAY: &str = concat!(
    "SELECT ",
    punch_columns!(),
    " FROM time_punches p LEFT JOIN work_locations l ON l.tenant_id = p.tenant_id AND l.id = p.work_location_id \
     WHERE p.tenant_id = $1 AND p.employee_id = $2 AND p.punched_at >= $3 AND p.punched_at < $4 \
     ORDER BY p.punched_at, p.id"
);

/// `GET /v1/me/punch-status`. Needs `time.punch.self` (403); a member with no employee: 404.
pub async fn status(
    module: &Attendance,
    caller: &Caller<'_>,
    session: PunchChannel,
) -> Result<PunchStatus, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller).await?;
    let now = database_now(&mut tx).await?;
    let settings = tenancy::settings::self_punch_settings(&mut tx).await?;
    let resolved = resolve_for(&mut tx, &employee, module.today()).await?;
    let places = places_of(&mut tx, &resolved.rules, &employee, now).await?;
    let zones = LocationZones::of(&mut tx, &[employee.id]).await?;
    let day = zones.local_date(employee.id, now);
    let next = day.succ_opt().unwrap_or(day);
    let rows = sqlx::query(TODAY)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee.id)
        .bind(zones.midnight(employee.id, day))
        .bind(zones.midnight(employee.id, next))
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list today's punches"))?;
    let today = rows
        .iter()
        .map(|row| to_punch(row).map(SelfPunch::from))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read today's punches"))?;
    let notice = notice_of(&mut tx, employee.id, &resolved.rules).await?;
    tx.commit().await?;
    let next_direction = match today.last().map(|punch| punch.direction) {
        Some(PunchDirection::In) => PunchDirection::Out,
        _ => PunchDirection::In,
    };
    Ok(PunchStatus {
        enabled: settings.enabled,
        policy: PunchStatusPolicy {
            name: resolved.policy.map(|policy| policy.name),
            mode: resolved.rules.mode,
            channels: resolved.rules.channels.clone(),
        },
        session_channel: session,
        next_direction,
        today,
        allowed_locations: allowed_locations(&places),
        notice,
    })
}

/// `POST /v1/me/privacy-notices/time.self_punch/acknowledgements`. Needs `time.punch.self`; 400 `channel`
/// NOT_SESSION_CHANNEL; 409 `version` NOTICE_VERSION_CHANGED (reload the text). Writes one `privacy_notice_acks` row
/// (never the consent ledger); the same version again changes nothing. Answers the notice, acknowledged.
pub async fn acknowledge_notice(
    module: &Attendance,
    caller: &Caller<'_>,
    session: PunchChannel,
    input: &PunchNoticeAckInput,
) -> Result<PunchNotice, AppError> {
    if input.channel != session {
        return Err(invalid("channel", "NOT_SESSION_CHANNEL"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller).await?;
    let rules = resolve_for(&mut tx, &employee, module.today()).await?.rules;
    let mut notice = notice_of(&mut tx, employee.id, &rules).await?;
    if input.version != notice.version {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "The privacy notice changed since it was shown. Show it again.".to_owned(),
            details: vec![field_error("version", "NOTICE_VERSION_CHANGED")],
        });
    }
    let now = database_now(&mut tx).await?;
    privacy::acks::record(
        &mut tx,
        employee.id,
        notice::SELF_PUNCH,
        &notice.version,
        notice_channel(session),
        now,
    )
    .await?;
    tx.commit().await?;
    notice.acknowledged = true;
    Ok(notice)
}

/// `GET /v1/time/punches/{punch_id}/position`. Needs `time.punch_position.read` (403 without it anywhere) AND a grant
/// covering the punch's employee: out of reach, another company's, none kept or already purged are one 404 (no
/// oracle). Every answer is audited (actor, punch, employee; never the coordinates).
pub async fn position(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    punch_id: Uuid,
) -> Result<PunchPosition, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, POSITION_READ).await?;
    let punch: Option<(Uuid, Option<i32>)> = sqlx::query_as(
        "SELECT employee_id, accuracy_m FROM time_punches WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(punch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read a punch"))?;
    let (employee_id, accuracy_m) = punch.ok_or_else(AppError::not_found)?;
    let (_, target) = employee_target(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if !grants.covers(&caller.principal, &target) {
        return Err(AppError::not_found());
    }
    let point: Option<(String, String)> = sqlx::query_as(
        "SELECT latitude::text, longitude::text FROM time_punch_positions WHERE tenant_id = $1 AND punch_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(punch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read a punch position"))?;
    let (latitude, longitude) = point.ok_or_else(AppError::not_found)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: POSITION_VIEWED,
            entity_type: "time_punch",
            entity_id: Some(punch_id),
            before: None,
            after: Some(json!({ "punch_id": punch_id, "employee_id": employee_id })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(PunchPosition {
        punch_id,
        latitude,
        longitude,
        accuracy_m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(latitude: &str, longitude: &str, accuracy_m: i32) -> SelfPunchPositionInput {
        SelfPunchPositionInput {
            latitude: latitude.into(),
            longitude: longitude.into(),
            accuracy_m,
            captured_at: Timestamp::from_datetime(
                DateTime::from_timestamp(1_800_000_000, 0).unwrap_or_default(),
            ),
            mocked: None,
        }
    }

    #[test]
    fn bounds_are_checked_without_the_database() {
        assert!(reported(&position("24.7136", "46.6753", 10)).is_some());
        assert!(reported(&position("90", "-180", 10_000)).is_some());
        for (latitude, longitude, accuracy) in [
            ("91", "46.6753", 10),
            ("24.7136", "-181", 10),
            ("NaN", "46.6753", 10),
            ("Infinity", "46.6753", 10),
            ("24.7136", "1e3", 10),
            ("", "46.6753", 10),
            ("24.7136", "46.6753", 0),
            ("24.7136", "46.6753", 10_001),
            ("24.7136", "46.6753", -5),
        ] {
            assert!(
                reported(&position(latitude, longitude, accuracy)).is_none(),
                "{latitude} {longitude} {accuracy}"
            );
        }
    }

    #[test]
    fn the_idempotency_text_never_holds_the_coordinates() {
        let input = SelfPunchInput {
            direction: PunchDirection::In,
            channel: PunchChannel::Web,
            position: Some(position("24.713612", "46.675311", 12)),
        };
        let text = request_text(&input);
        assert!(!text.contains("24.71"), "{text}");
        assert!(!text.contains("46.67"), "{text}");
        assert!(text.starts_with("IN|WEB|"), "{text}");
        let mut other = input.clone();
        other.direction = PunchDirection::Out;
        assert_ne!(request_text(&other), text);
        let none = SelfPunchInput {
            position: None,
            ..input
        };
        assert_eq!(request_text(&none), "IN|WEB|none");
    }

    #[test]
    fn the_debug_form_of_a_position_hides_the_coordinates() {
        let shown = format!("{:?}", position("24.713612", "46.675311", 12));
        assert!(!shown.contains("24.713612"), "{shown}");
        assert!(!shown.contains("46.675311"), "{shown}");
    }

    #[test]
    fn every_refusal_has_a_fixed_message() {
        use SelfPunchRefusalCode as C;
        for code in [
            C::SelfPunchOff,
            C::SelfPunchBlocked,
            C::ChannelNotAllowed,
            C::PrivacyNoticeRequired,
            C::PositionRequired,
            C::InvalidPosition,
            C::LowAccuracy,
            C::StalePosition,
            C::MockedPosition,
            C::OutsideFence,
            C::NoPlaceToday,
            C::NoFencedLocation,
            C::DeviceNotBound,
            C::DeviceBoundToOther,
            C::IdempotencyKeyReused,
        ] {
            assert!(!code.message().is_empty());
            assert!(!code.message().to_lowercase().contains("verified"));
        }
    }
}
