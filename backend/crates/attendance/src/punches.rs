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
use crate::sheet::{FactDays, SheetDifferenceCause, fact_changed};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchSource {
    Manual,
    Import,
}

impl PunchSource {
    pub const fn db_value(self) -> &'static str {
        match self {
            PunchSource::Manual => "MANUAL",
            PunchSource::Import => "IMPORT",
        }
    }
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
         RETURNING id, employee_id, punched_at, direction, source, recorded_by_membership_id, created_at, note",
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
    fact_changed(
        module.calendar.as_ref(),
        &mut tx,
        &[FactDays::of_punch(input.employee_id, at)],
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
        let facts: Vec<FactDays> = employees
            .iter()
            .zip(&instants)
            .map(|(employee, at)| FactDays::of_punch(*employee, *at))
            .collect();
        fact_changed(
            module.calendar.as_ref(),
            &mut tx,
            &facts,
            SheetDifferenceCause::Punch,
        )
        .await?;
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
    let rows = sqlx::query(
        "SELECT id, employee_id, punched_at, direction, source, recorded_by_membership_id, created_at, note \
         FROM time_punches WHERE tenant_id = $1 AND employee_id = $2 AND punched_at >= $3 AND punched_at < $4 \
           AND ($5::timestamptz IS NULL OR (punched_at, id) > ($5, $6)) \
         ORDER BY punched_at, id LIMIT $7",
    )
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

fn to_punch(row: &sqlx::postgres::PgRow) -> Result<PunchRecord, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(format!("unknown {what}").into());
    let direction: String = row.try_get("direction")?;
    let source: String = row.try_get("source")?;
    let punched_at: DateTime<Utc> = row.try_get("punched_at")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    Ok(PunchRecord {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        punched_at: Timestamp::from_datetime(punched_at),
        direction: PunchDirection::from_db(&direction).ok_or_else(|| decode("direction"))?,
        source: match source.as_str() {
            "MANUAL" => PunchSource::Manual,
            "IMPORT" => PunchSource::Import,
            _ => return Err(decode("source")),
        },
        recorded_by_membership_id: row.try_get("recorded_by_membership_id")?,
        created_at: Timestamp::from_datetime(created_at),
        note: row.try_get("note")?,
    })
}
