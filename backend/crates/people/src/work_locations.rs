//! The company's own list of places of work (T-0200). A location is archived, never deleted: the
//! history of people who worked there keeps its name. An employee gets one through a dated
//! employment change.
//!
//! A location may have a manager (T-0236): the head who answers an approval step «branch
//! manager» for the people who work there ([`crate::heads`]). Set and cleared by [`set_head`],
//! with the version the person saw.
//!
//! A location may have a geofence for self check-in / check-out (T-0242, [`crate::fences`]).
//!
//! A location may belong to one of the company's areas (T-0249 S2, [`crate::areas`]) and may
//! have its own time zone (IANA id; none = the company's): attendance reads the day borders and
//! shift times of the people who work there in it ([`time_zones`]).

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::areas;
use crate::common::{
    Check, db_text, field_error, is_code, present, query_failed, trimmed, write_failed,
};
use crate::fences::{self, WorkLocationFence};
use crate::heads::{self, Headed, OrgUnitHead};
use crate::service_dates::{ServiceDates, every_day};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const WORK_LOCATION_CREATE: Action = Action::new("people.work_location.create");
pub const WORK_LOCATION_UPDATE: Action = Action::new("people.work_location.update");
pub const WORK_LOCATION_SET_HEAD: Action = Action::new("people.work_location.set_head");
/// Constraint-name fragment → API field.
const FIELDS: &[(&str, &str)] = &[("code", "code"), ("area", "area_id")];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkLocationStatus {
    Active,
    Archived,
}

db_text!(WorkLocationStatus {
    Active => "ACTIVE",
    Archived => "ARCHIVED",
});

/// The writable fields of a work location (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WorkLocationInput {
    /// 1–30 letters, digits, `_` or `-`; unique in the company.
    pub code: Option<String>,
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    /// 1–100 characters.
    pub city: Option<String>,
    /// ARCHIVED = nobody new can be moved there; people who are there stay. ACTIVE on creation.
    pub status: WorkLocationStatus,
    /// One of the company's areas (switched on when it is set or changed); null = none. Left out =
    /// unchanged (none on creation), so that older clients keep the area (T-0249 S2).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Uuid>))]
    #[serde(default, deserialize_with = "present")]
    pub area_id: Option<Option<Uuid>>,
    /// IANA time zone id (for example `Asia/Dubai`); null = the company's. Left out = unchanged
    /// (the company's on creation). Attendance day borders of the people who work there use it.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>, example = "Asia/Dubai"))]
    #[serde(default, deserialize_with = "present")]
    pub time_zone: Option<Option<String>>,
}

/// The area of a work location, as its list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkLocationArea {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    /// ISO 3166-1 alpha-3.
    pub country: String,
    pub active: bool,
}

/// A place of work of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkLocation {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub city: Option<String>,
    pub status: WorkLocationStatus,
    /// Active employees who work there today.
    pub active_employee_count: i64,
    /// The manager of the location (approval step BRANCH_MANAGER); null = none. Always sent (not
    /// required in the contract so that older clients and mocks stay valid, T-0236).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub head: Option<OrgUnitHead>,
    /// +1 on every change (fields, manager or fence). Always sent (see `head`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub version: i32,
    /// The geofence of self check-in / check-out (T-0242); null = none, the location never matches a punch.
    /// Always sent (not required in the contract, see `head`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub fence: Option<WorkLocationFence>,
    /// The area of the location (T-0249 S2); null = none. Always sent (not required in the
    /// contract, see `head`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub area: Option<WorkLocationArea>,
    /// IANA time zone of the location; null = the company's. Always sent (see `area`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub time_zone: Option<String>,
}

/// Set (or with a null `employee_id`, clear) the manager of a work location.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WorkLocationHeadInput {
    /// An ACTIVE employee of this company; null clears the manager.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "heads::present_or_null")]
    pub employee_id: Option<Uuid>,
    /// Manager since this day (not in the future, not before his hire date). Omitted = today, or the
    /// recorded day when he is already the manager.
    #[serde(default)]
    pub since: Option<CivilDate>,
    /// The `version` of the location the person saw.
    pub expected_version: i32,
}

/// Every work location, active ones first, then by Arabic name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkLocationList {
    pub items: Vec<WorkLocation>,
}

/// Needs `people.employee.read`.
pub async fn list(ctx: &Ctx<'_>) -> Result<WorkLocationList, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let items = read(&mut tx, None).await?;
    tx.commit().await?;
    Ok(WorkLocationList { items })
}

/// Needs `people.employee.write`. 409 DUPLICATE on `code`. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &WorkLocationInput,
) -> Result<WorkLocation, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    if input.status == WorkLocationStatus::Archived {
        let mut check = Check::default();
        check.fail("status", "INVALID_VALUE");
        check.finish()?;
    }
    let area_id = input.area_id.flatten();
    areas::check_area(&mut tx, None, area_id).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, code, name_ar, name_en, city, area_id, time_zone) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(&input.city)
    .bind(area_id)
    .bind(input.time_zone.clone().flatten())
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create work location", FIELDS))?;
    let after = find(&mut tx, id).await?;
    let values = (None, Some(snapshot(&after)));
    record(&mut tx, ctx, meta, WORK_LOCATION_CREATE, id, values).await?;
    tx.commit().await?;
    Ok(after)
}

/// Replaces every field; archives or reopens through `status`. Needs `people.employee.write`.
/// Audited when something changes. Another time zone: `follows` hears of every day of the people
/// who work there now, in the same transaction (q709-3).
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &WorkLocationInput,
    follows: &dyn ServiceDates,
) -> Result<WorkLocation, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let before = find(&mut tx, id).await?;
    let before_area = before.area.as_ref().map(|area| area.id);
    let area_id = input.area_id.unwrap_or(before_area);
    let time_zone = input.time_zone.unwrap_or_else(|| before.time_zone.clone());
    let zone_moves = time_zone != before.time_zone;
    if zone_moves {
        follows.before_change(&mut tx).await?;
    }
    areas::check_area(&mut tx, before_area, area_id).await?;
    sqlx::query(
        "UPDATE work_locations SET code = $3, name_ar = $4, name_en = $5, city = $6, status = $7, area_id = $8, \
           time_zone = $9, \
           version = CASE WHEN (code, name_ar, name_en, city, status, area_id, time_zone) \
                               IS DISTINCT FROM ($3, $4, $5, $6, $7, $8, $9) \
                          THEN version + 1 ELSE version END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(&input.city)
    .bind(input.status.db_value())
    .bind(area_id)
    .bind(time_zone)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update work location", FIELDS))?;
    let after = find(&mut tx, id).await?;
    if snapshot(&before) != snapshot(&after) {
        let values = (Some(snapshot(&before)), Some(snapshot(&after)));
        record(&mut tx, ctx, meta, WORK_LOCATION_UPDATE, id, values).await?;
    }
    if zone_moves {
        for employee in people_at(&mut tx, id).await? {
            follows.changed(&mut tx, every_day(employee)).await?;
        }
    }
    tx.commit().await?;
    Ok(after)
}

/// The employees whose work location is `location` now, by id.
async fn people_at(tx: &mut TenantTx, location: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM employees WHERE tenant_id = $1 AND work_location_id = $2 ORDER BY id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(location)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the people of a work location"))
}

/// The own time zone of a work location (none: no location, or one without a zone).
pub(crate) async fn zone_of(
    tx: &mut TenantTx,
    location: Option<Uuid>,
) -> Result<Option<String>, AppError> {
    let Some(location) = location else {
        return Ok(None);
    };
    let zone: Option<Option<String>> =
        sqlx::query_scalar("SELECT time_zone FROM work_locations WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(location)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read the time zone of a work location"))?;
    Ok(zone.flatten())
}

/// Sets or clears the manager. Needs `people.employee.write` for the whole company, also to name
/// oneself: a manager is an approver (as an org unit head, T-0183). 404 unknown location; 409
/// `expected_version` STALE_VERSION; 400 `employee_id` NOT_FOUND (also another company's employee) /
/// INACTIVE, `since` IN_THE_FUTURE / BEFORE_HIRE_DATE / NOT_ALLOWED (a date without a manager).
/// The same manager and day again changes nothing. Audited when something changes.
pub async fn set_head(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &WorkLocationHeadInput,
) -> Result<WorkLocation, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    lock_version(&mut tx, id, input.expected_version).await?;
    let before = find(&mut tx, id).await?;
    let since = heads::checked_since(
        &mut tx,
        before.head.as_ref(),
        input.employee_id,
        input.since,
    )
    .await?;
    sqlx::query(
        "UPDATE work_locations SET head_employee_id = $3, head_since = $4, \
           version = CASE WHEN (head_employee_id, head_since) IS DISTINCT FROM ($3, $4) \
                          THEN version + 1 ELSE version END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.employee_id)
    .bind(since)
    .execute(&mut *tx)
    .await
    .map_err(write_failed(
        "store work location head",
        &[("head_employee", "employee_id")],
    ))?;
    let after = find(&mut tx, id).await?;
    if after.version != before.version {
        let values = (Some(head_snapshot(&before)), Some(head_snapshot(&after)));
        record(&mut tx, ctx, meta, WORK_LOCATION_SET_HEAD, id, values).await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// Locks the location for a change: 404 unknown; 409 `expected_version` STALE_VERSION when `expected` is not
/// its version. Two edits at once: the second waits and then sees the first one's version.
pub(crate) async fn lock_version(
    tx: &mut TenantTx,
    id: Uuid,
    expected: i32,
) -> Result<(), AppError> {
    let locked: Option<i32> = sqlx::query_scalar(
        "SELECT version FROM work_locations WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock work location"))?;
    let Some(version) = locked else {
        return Err(AppError::not_found());
    };
    if version != expected {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "This work location was changed since you read it. Read it again.".to_owned(),
            details: vec![field_error("expected_version", "STALE_VERSION")],
        });
    }
    Ok(())
}

/// Ids only: the audit row names no person.
fn head_snapshot(location: &WorkLocation) -> serde_json::Value {
    serde_json::json!({
        "head_employee_id": location.head.as_ref().map(|head| head.employee.id),
        "head_since": location.head.as_ref().map(|head| head.since),
        "version": location.version,
    })
}

fn validate(input: &WorkLocationInput) -> Result<WorkLocationInput, AppError> {
    let mut check = Check::default();
    let validated = WorkLocationInput {
        code: check.opt_format("code", &input.code, trimmed, is_code),
        name_ar: check.text("name_ar", &input.name_ar, 200),
        name_en: check.text("name_en", &input.name_en, 200),
        city: check.opt_text("city", &input.city, 100),
        status: input.status,
        area_id: input.area_id,
        time_zone: input.time_zone.as_ref().map(|zone| {
            zone.as_deref()
                .map(|zone| check.format("time_zone", zone, trimmed, is_time_zone))
        }),
    };
    check.finish()?;
    Ok(validated)
}

/// An IANA time zone id that the bundled zone database knows (`jiff`, the same database as the
/// company clock of the tasks), at most 64 characters (the column's CHECK).
fn is_time_zone(value: &str) -> bool {
    value.len() <= 64
        && value
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'/' | b'-'))
        && jiff::tz::TimeZone::get(value).is_ok()
}

/// The own time zone of the work location of each of `employees` that has one (T-0249 S2), for
/// attendance: an employee left out works at no location or at one without its own zone (the
/// company's). Inside the caller's transaction; no permission check (the caller checks its own).
pub async fn time_zones(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, String>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT e.id, l.time_zone FROM employees e \
         JOIN work_locations l ON l.tenant_id = e.tenant_id AND l.id = e.work_location_id \
         WHERE e.tenant_id = $1 AND e.id = ANY ($2) AND l.time_zone IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read work location time zones"))?;
    Ok(rows.into_iter().collect())
}

pub(crate) async fn find(tx: &mut TenantTx, id: Uuid) -> Result<WorkLocation, AppError> {
    read(tx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

async fn read(tx: &mut TenantTx, id: Option<Uuid>) -> Result<Vec<WorkLocation>, AppError> {
    let rows = sqlx::query(
        "SELECT l.id, l.code, l.name_ar, l.name_en, l.city, l.status, l.version, l.fence_radius_m, \
           (l.latitude * 1000000)::int AS latitude_e6, (l.longitude * 1000000)::int AS longitude_e6, \
           (SELECT count(*) FROM employees e WHERE e.tenant_id = l.tenant_id \
              AND e.work_location_id = l.id AND e.status = 'ACTIVE') AS active_employee_count, \
           l.time_zone, a.id AS area_id, a.name_ar AS area_name_ar, a.name_en AS area_name_en, \
           a.country AS area_country, a.active AS area_active \
         FROM work_locations l LEFT JOIN areas a ON a.tenant_id = l.tenant_id AND a.id = l.area_id \
         WHERE l.tenant_id = $1 AND ($2::uuid IS NULL OR l.id = $2) \
         ORDER BY l.status, l.name_ar, l.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read work locations"))?;
    let mut locations = rows
        .iter()
        .map(to_location)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read work location"))?;
    let ids: Vec<Uuid> = locations.iter().map(|location| location.id).collect();
    let mut found = heads::read_heads(tx, Headed::WorkLocation, &ids).await?;
    for location in &mut locations {
        location.head = found.remove(&location.id);
    }
    Ok(locations)
}

fn to_location(row: &sqlx::postgres::PgRow) -> Result<WorkLocation, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let area_id: Option<Uuid> = row.try_get("area_id")?;
    let area = area_id
        .map(|id| -> Result<WorkLocationArea, sqlx::Error> {
            Ok(WorkLocationArea {
                id,
                name_ar: row.try_get("area_name_ar")?,
                name_en: row.try_get("area_name_en")?,
                country: row.try_get("area_country")?,
                active: row.try_get("area_active")?,
            })
        })
        .transpose()?;
    Ok(WorkLocation {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        city: row.try_get("city")?,
        status: WorkLocationStatus::from_db(&status)?,
        active_employee_count: row.try_get("active_employee_count")?,
        head: None,
        version: row.try_get("version")?,
        fence: fences::fence_of(row)?,
        area,
        time_zone: row.try_get("time_zone")?,
    })
}

fn snapshot(location: &WorkLocation) -> serde_json::Value {
    serde_json::json!({
        "code": location.code,
        "name_ar": location.name_ar,
        "name_en": location.name_en,
        "city": location.city,
        "status": location.status,
        "area_id": location.area.as_ref().map(|area| area.id),
        "time_zone": location.time_zone,
    })
}

pub(crate) async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (Option<serde_json::Value>, Option<serde_json::Value>),
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: "work_location",
        entity_id: Some(id),
        before,
        after,
    };
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        event,
    )
    .await?;
    Ok(())
}
