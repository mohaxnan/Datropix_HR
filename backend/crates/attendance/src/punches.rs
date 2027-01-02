//! Punches: check-in / check-out records. HR enters one by hand or imports the biometric export
//! file ([`crate::csv_import`]); both need `time.punch.manage` with a scope covering the employee.
//! Punches are append-only: the same employee + instant + direction is stored once (a re-imported
//! file adds nothing), and a wrong punch is fixed by an attendance correction.

use std::collections::{BTreeMap, HashMap};

use access::{Caller, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::compute::{Punch, PunchDirection, local_instant};
use crate::csv_import::{self, LineError};
use crate::punch_location::{LocationVerdict, PunchFlag};
use crate::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use crate::zones::LocationZones;
use crate::{
    ATTENDANCE_READ, Attendance, PUNCH_MANAGE, field_error, invalid, query_failed,
    require_on_employee,
};

pub const PUNCH_CREATE: Action = Action::new("time.punch.create");
pub const PUNCH_IMPORT: Action = Action::new("time.punch.import");
/// A punch may be at most this far in the future (clock skew of the device).
pub const FUTURE_TOLERANCE_MINUTES: i64 = 5;
/// The largest import file (characters).
pub const MAX_FILE_CHARS: usize = 1_500_000;
/// Longest range of a punch list.
pub const MAX_RANGE_DAYS: i64 = 62;

/// The columns [`to_punch`] reads, from `time_punches p LEFT JOIN work_locations l`.
macro_rules! punch_columns {
    () => {
        "p.id, p.employee_id, p.punched_at, p.direction, p.source, p.recorded_by_membership_id, p.created_at, \
         p.note, p.location_verdict, p.work_location_id, p.distance_m, p.accuracy_m, p.flags, \
         l.name_ar AS location_name_ar, l.name_en AS location_name_en"
    };
}
pub(crate) use punch_columns;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchSource {
    Manual,
    Import,
    /// The employee himself, in the browser (T-0242 slice 2).
    SelfWeb,
    /// The employee himself, in the phone app (Phase 5).
    SelfMobile,
}

impl PunchSource {
    pub const fn db_value(self) -> &'static str {
        match self {
            PunchSource::Manual => "MANUAL",
            PunchSource::Import => "IMPORT",
            PunchSource::SelfWeb => "SELF_WEB",
            PunchSource::SelfMobile => "SELF_MOBILE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [
            PunchSource::Manual,
            PunchSource::Import,
            PunchSource::SelfWeb,
            PunchSource::SelfMobile,
        ]
        .into_iter()
        .find(|source| source.db_value() == value)
    }
}

/// A work location as a punch names it (company data, never a coordinate).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchPlace {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

/// A punch entered by hand.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PunchInput {
    pub employee_id: Uuid,
    pub punched_at: Timestamp,
    pub direction: PunchDirection,
    /// Why it was entered by hand, 3-300 characters (T-0149). Never written to the audit log.
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchRecord {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub punched_at: Timestamp,
    pub direction: PunchDirection,
    pub source: PunchSource,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recorded_by_membership_id: Option<Uuid>,
    pub created_at: Timestamp,
    /// The note of a punch entered by hand (T-0149). Always sent.
    pub note: Option<String>,
    /// Inside / outside a fence for a self-punch; NOT_CHECKED for HR entry and imports (T-0242).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub verdict: LocationVerdict,
    /// The fenced location a self-punch was inside; null otherwise.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub location: Option<PunchPlace>,
    /// Metres to the matched fence, or to the nearest one when outside; null when not checked or no fence exists.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub distance_m: Option<i32>,
    /// The accuracy the device reported, metres (self-punches only).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accuracy_m: Option<i32>,
    /// OUTSIDE_FENCE / LOW_ACCURACY / MOCKED_POSITION of an accepted self-punch; empty otherwise. A punch never carries
    /// coordinates here (they are read one by one with time.punch_position.read).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub flags: Vec<PunchFlag>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchPage {
    pub items: Vec<PunchRecord>,
    pub page: PageInfo,
}

/// The biometric export file as text (see the import operation for the format).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PunchImportInput {
    /// The file content: `employee code, timestamp, in/out` per line (at most 20 000 lines).
    pub csv: String,
}

/// What an import did. Bad lines are reported by line number and code only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchImportResult {
    /// Valid lines (stored now or already stored before).
    pub valid_lines: i64,
    /// New punches stored.
    pub imported: i64,
    /// Valid lines that were already stored (re-imported file).
    pub duplicates: i64,
    pub errors: Vec<LineError>,
}

// --- write ----------------------------------------------------------------------------------------

/// Needs `time.punch.manage` covering the employee. 409 when the same punch exists. Audited.
pub async fn create(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &PunchInput,
) -> Result<PunchRecord, AppError> {
    let at = input.punched_at.as_datetime();
    if at > module.now() + Duration::minutes(FUTURE_TOLERANCE_MINUTES) {
        return Err(invalid("punched_at", "IN_THE_FUTURE"));
    }
    let note = match input.note.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(text) if (3..=300).contains(&text.chars().count()) => Some(text),
        Some(_) => return Err(invalid("note", "INVALID_LENGTH")),
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    require_on_employee(&mut tx, caller, PUNCH_MANAGE, input.employee_id).await?;
    let row = sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, recorded_by_membership_id, note) \
         VALUES ($1, $2, $3, $4, 'MANUAL', $5, $6) ON CONFLICT DO NOTHING \
         RETURNING id, employee_id, punched_at, direction, source, recorded_by_membership_id, created_at, note, \
           location_verdict, work_location_id, distance_m, accuracy_m, flags, \
           NULL::text AS location_name_ar, NULL::text AS location_name_en",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(at)
    .bind(input.direction.db_value())
    .bind(caller.principal.membership_id)
    .bind(note)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert punch"))?;
    let Some(row) = row else {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "This punch is already recorded.".to_owned(),
            details: vec![field_error("punched_at", "DUPLICATE")],
        });
    };
    let created = to_punch(&row).map_err(query_failed("read punch"))?;
    let zones = LocationZones::of(&mut tx, &[input.employee_id]).await?;
    let day = zones.local_date(input.employee_id, at);
    fact_changed(
        module.ports(),
        &mut tx,
        &[FactDays::of_punch(input.employee_id, day)],
        SheetDifferenceCause::Punch,
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PUNCH_CREATE,
            entity_type: "time_punch",
            entity_id: Some(created.id),
            before: None,
            after: Some(json!({
                "employee_id": created.employee_id, "punched_at": created.punched_at,
                "direction": created.direction.db_value(),
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `time.punch.manage`; each line's employee must be in the caller's scope. Valid lines are
/// stored (duplicates skipped), bad lines reported (line + code). 400 for an empty or oversized
/// file. Audited (counts only).
pub async fn import(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &PunchImportInput,
) -> Result<PunchImportResult, AppError> {
    if input.csv.len() > MAX_FILE_CHARS {
        return Err(invalid("csv", "TOO_LARGE"));
    }
    let parsed = csv_import::parse(&input.csv);
    if parsed.too_long {
        return Err(invalid("csv", "TOO_MANY_LINES"));
    }
    if parsed.punches.is_empty() && parsed.errors.is_empty() {
        return Err(invalid("csv", "EMPTY"));
    }
    let mut errors = parsed.errors;
    let latest = module.now() + Duration::minutes(FUTURE_TOLERANCE_MINUTES);

    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, PUNCH_MANAGE).await?;
    let mut codes: Vec<String> = parsed
        .punches
        .iter()
        .map(|p| p.employee_code.clone())
        .collect();
    codes.sort();
    codes.dedup();
    let ids = people::directory::employees_by_code(&mut tx, &codes).await?;
    // Scope per employee (once each).
    let mut allowed: HashMap<Uuid, bool> = HashMap::new();
    for id in ids.values() {
        let covered = if grants.has_all() {
            true
        } else {
            match people::directory::subject_of_employee(&mut tx, *id).await? {
                Some(subject) => grants.covers(&caller.principal, &Target::Subject(subject)),
                None => false,
            }
        };
        allowed.insert(*id, covered);
    }
    let (mut employees, mut instants, mut directions) = (Vec::new(), Vec::new(), Vec::new());
    for punch in &parsed.punches {
        let Some(id) = ids.get(&punch.employee_code) else {
            errors.push(LineError::new(punch.line, "UNKNOWN_EMPLOYEE"));
            continue;
        };
        if !allowed.get(id).copied().unwrap_or(false) {
            errors.push(LineError::new(punch.line, "OUT_OF_SCOPE"));
            continue;
        }
        if punch.at > latest {
            errors.push(LineError::new(punch.line, "FUTURE_TIMESTAMP"));
            continue;
        }
        employees.push(*id);
        instants.push(punch.at);
        directions.push(punch.direction.db_value());
    }
    errors.sort_by_key(|e| e.line);
    let valid = employees.len();
    let imported = insert_many(
        &mut tx,
        &employees,
        &instants,
        &directions,
        PunchSource::Import,
        Some(caller.principal.membership_id),
    )
    .await?;
    if imported > 0 {
        let zones = LocationZones::of(&mut tx, &employees).await?;
        let facts: Vec<FactDays> = employees
            .iter()
            .zip(&instants)
            .map(|(employee, at)| FactDays::of_punch(*employee, zones.local_date(*employee, *at)))
            .collect();
        fact_changed(module.ports(), &mut tx, &facts, SheetDifferenceCause::Punch).await?;
    }
    let valid_lines = i64::try_from(valid).map_err(|_| AppError::internal())?;
    let edge = |at: Option<&DateTime<Utc>>| at.map(|at| Timestamp::from_datetime(*at));
    let (first, last) = (edge(instants.iter().min()), edge(instants.iter().max()));
    let result = PunchImportResult {
        valid_lines,
        imported,
        duplicates: valid_lines - imported,
        errors,
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PUNCH_IMPORT,
            entity_type: "time_punch",
            entity_id: None,
            before: None,
            after: Some(json!({
                "valid_lines": result.valid_lines, "imported": result.imported,
                "duplicates": result.duplicates, "error_lines": result.errors.len(),
                // Which time the file is about: a payroll run of another month goes on (T-0223).
                "first_punched_at": first, "last_punched_at": last,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

/// Stores punches in one statement (duplicates skipped); returns how many were new.
pub(crate) async fn insert_many(
    tx: &mut TenantTx,
    employees: &[Uuid],
    instants: &[DateTime<Utc>],
    directions: &[&str],
    source: PunchSource,
    recorded_by: Option<Uuid>,
) -> Result<i64, AppError> {
    if employees.is_empty() {
        return Ok(0);
    }
    let done = sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, recorded_by_membership_id) \
         SELECT $1, t.employee_id, t.punched_at, t.direction, $5, $6 \
         FROM UNNEST($2::uuid[], $3::timestamptz[], $4::text[]) AS t(employee_id, punched_at, direction) \
         ON CONFLICT DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(instants)
    .bind(directions)
    .bind(source.db_value())
    .bind(recorded_by)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert punches"))?;
    i64::try_from(done.rows_affected()).map_err(|_| AppError::internal())
}

// --- read -----------------------------------------------------------------------------------------

/// Needs `time.attendance.read` covering the employee. Punches of `from..=to` (local Saudi dates,
/// at most 62 days), oldest first.
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
    employee_id: Uuid,
    from: CivilDate,
    to: CivilDate,
    page: &PageRequest,
) -> Result<PunchPage, AppError> {
    let (from, to) = check_range(from, to)?;
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    require_on_employee(&mut tx, caller, ATTENDANCE_READ, employee_id).await?;
    let (start, end) = local_range(from, to);
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        punch_columns!(),
        " FROM time_punches p LEFT JOIN work_locations l \
           ON l.tenant_id = p.tenant_id AND l.id = p.work_location_id \
         WHERE p.tenant_id = $1 AND p.employee_id = $2 AND p.punched_at >= $3 AND p.punched_at < $4 \
           AND ($5::timestamptz IS NULL OR (p.punched_at, p.id) > ($5, $6)) \
         ORDER BY p.punched_at, p.id LIMIT $7"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(start)
    .bind(end)
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list punches"))?;
    tx.commit().await?;
    let mut items = rows
        .iter()
        .map(to_punch)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read punch"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.punched_at.as_datetime().timestamp_micros(),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(PunchPage { items, page })
}

/// `from..=to` checked: not reversed, at most [`MAX_RANGE_DAYS`].
pub(crate) fn check_range(
    from: CivilDate,
    to: CivilDate,
) -> Result<(NaiveDate, NaiveDate), AppError> {
    let (from, to) = (from.as_naive(), to.as_naive());
    if to < from {
        return Err(invalid("to", "BEFORE_FROM"));
    }
    if (to - from).num_days() >= MAX_RANGE_DAYS {
        return Err(invalid("to", "RANGE_TOO_LONG"));
    }
    Ok((from, to))
}

/// The instants of local midnight at `from` and the local midnight after `to`.
pub(crate) fn local_range(from: NaiveDate, to: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    let next = to.succ_opt().unwrap_or(to);
    (
        local_instant(from, chrono::NaiveTime::MIN),
        local_instant(next, chrono::NaiveTime::MIN),
    )
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let micros: i64 = micros.parse().map_err(|_| bad())?;
    let at = DateTime::from_timestamp_micros(micros).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Did anyone of `employees` punch, from any source, on a Saudi day of `from..=to`? Payroll asks
/// before it uses attendance (T-0182).
pub async fn any_punch(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<bool, AppError> {
    let start = local_instant(from, NaiveTime::MIN);
    let end = local_instant(to, NaiveTime::MIN) + Duration::days(1);
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_punches WHERE tenant_id = $1 AND employee_id = ANY($2) \
         AND punched_at >= $3 AND punched_at < $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(start)
    .bind(end)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check for punches"))
}

/// The Saudi day of the first punch, from any source, of each (employee, day) after that day; `None` = none. Leave asks it
/// to see who is back (T-0153).
pub async fn first_days_after(
    tx: &mut TenantTx,
    wanted: &[(Uuid, NaiveDate)],
) -> Result<Vec<Option<NaiveDate>>, AppError> {
    let employees: Vec<Uuid> = wanted.iter().map(|(employee, _)| *employee).collect();
    let from: Vec<DateTime<Utc>> = wanted
        .iter()
        .map(|(_, day)| local_instant(*day, NaiveTime::MIN) + Duration::days(1))
        .collect();
    let first: Vec<Option<DateTime<Utc>>> = sqlx::query_scalar(
        "SELECT (SELECT min(p.punched_at) FROM time_punches p WHERE p.tenant_id = $1 AND p.employee_id = w.employee_id \
         AND p.punched_at >= w.since) \
         FROM UNNEST($2::uuid[], $3::timestamptz[]) WITH ORDINALITY AS w (employee_id, since, n) ORDER BY w.n",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the first punch after a day"))?;
    Ok(first
        .into_iter()
        .map(|at| at.map(approvals::saudi_date))
        .collect())
}

/// The punches of `employees` between two instants, per employee, oldest first.
pub(crate) async fn punches_between(
    tx: &mut TenantTx,
    employees: &[Uuid],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<BTreeMap<Uuid, Vec<Punch>>, AppError> {
    let rows: Vec<(Uuid, DateTime<Utc>, String)> = sqlx::query_as(
        "SELECT employee_id, punched_at, direction FROM time_punches \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND punched_at >= $3 AND punched_at < $4 \
         ORDER BY employee_id, punched_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(start)
    .bind(end)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read punches"))?;
    let mut map: BTreeMap<Uuid, Vec<Punch>> = BTreeMap::new();
    for (employee, at, direction) in rows {
        if let Some(direction) = PunchDirection::from_db(&direction) {
            map.entry(employee)
                .or_default()
                .push(Punch { at, direction });
        }
    }
    Ok(map)
}

pub(crate) fn to_punch(row: &sqlx::postgres::PgRow) -> Result<PunchRecord, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(format!("unknown {what}").into());
    let direction: String = row.try_get("direction")?;
    let source: String = row.try_get("source")?;
    let punched_at: DateTime<Utc> = row.try_get("punched_at")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let verdict: Option<String> = row.try_get("location_verdict")?;
    let location_id: Option<Uuid> = row.try_get("work_location_id")?;
    let name_ar: Option<String> = row.try_get("location_name_ar")?;
    let name_en: Option<String> = row.try_get("location_name_en")?;
    let flags: Option<Vec<String>> = row.try_get("flags")?;
    let mut flags: Vec<PunchFlag> = flags
        .unwrap_or_default()
        .iter()
        .filter_map(|flag| PunchFlag::from_db(flag.as_str()))
        .collect();
    flags.sort_unstable();
    flags.dedup();
    Ok(PunchRecord {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        punched_at: Timestamp::from_datetime(punched_at),
        direction: PunchDirection::from_db(&direction).ok_or_else(|| decode("direction"))?,
        source: PunchSource::from_db(&source).ok_or_else(|| decode("source"))?,
        recorded_by_membership_id: row.try_get("recorded_by_membership_id")?,
        created_at: Timestamp::from_datetime(created_at),
        note: row.try_get("note")?,
        verdict: LocationVerdict::from_db(verdict.as_deref()),
        location: match (location_id, name_ar, name_en) {
            (Some(id), Some(name_ar), Some(name_en)) => Some(PunchPlace {
                id,
                name_ar,
                name_en,
            }),
            _ => None,
        },
        distance_m: row.try_get("distance_m")?,
        accuracy_m: row.try_get("accuracy_m")?,
        flags,
    })
}
