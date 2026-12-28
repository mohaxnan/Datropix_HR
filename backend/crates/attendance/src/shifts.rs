//! The T-0120 view of shifts and shift assignments (`/v1/time/shifts`, `/v1/time/shift-assignments`),
//! kept so the current screens work while the T-0144 pattern / roster API takes over. Shifts are work
//! patterns ([`crate::patterns`]); resolution lives in [`crate::book`]. T-0144 D4: an edit of the
//! times applies from tomorrow — past days keep the version they had. The legacy assignment list
//! shows PUBLISHED rows with a pattern only (drafts and rest days live in the roster).

use std::collections::HashMap;

use access::{Caller, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{NaiveDate, NaiveTime};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::compute::PatternKind;
use crate::patterns::{
    Normalized, PatternRecord, PatternSettings, PeriodRow, RowFlags, guard_reactivation, insert,
    load_records, replace_from, set_default,
};
use crate::roster_requests;
use crate::sheet::{Affected, any_confirmed, refuse_confirmed_days};
use crate::{
    ATTENDANCE_READ, Attendance, SHIFT_MANAGE, ensure_setup, field_error, invalid, query_failed,
};

pub const SHIFT_CREATE: Action = Action::new("time.shift.create");
pub const SHIFT_UPDATE: Action = Action::new("time.shift.update");
pub const ASSIGNMENT_CREATE: Action = Action::new("time.shift_assignment.create");
pub const ASSIGNMENT_DELETE: Action = Action::new("time.shift_assignment.delete");
/// Longest grace (minutes).
pub const MAX_GRACE_MINUTES: i32 = 240;

macro_rules! assignment_columns {
    () => {
        "id, shift_id, employee_id, org_unit_id, effective_from, effective_to"
    };
}

/// A new shift.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ShiftInput {
    /// `^[A-Z][A-Z0-9_]{0,30}$`, unique in the company.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// Local Saudi time `HH:MM`.
    pub start_time: String,
    /// Local Saudi time `HH:MM`; at or before `start_time` = the shift ends the next day.
    pub end_time: String,
    /// 0–240: late arrival / early leave within it is not counted.
    pub grace_minutes: i32,
    /// ISO weekdays (1 = Monday … 7 = Sunday) the shift works.
    pub work_days: Vec<u8>,
    /// The shift of every employee without an assignment (one per company; setting it moves it).
    pub is_default: bool,
    pub active: bool,
}

impl ShiftInput {
    fn details(&self) -> ShiftDetails {
        ShiftDetails {
            name_ar: self.name_ar.clone(),
            name_en: self.name_en.clone(),
            start_time: self.start_time.clone(),
            end_time: self.end_time.clone(),
            grace_minutes: self.grace_minutes,
            work_days: self.work_days.clone(),
            is_default: self.is_default,
            active: self.active,
        }
    }
}

/// The editable part of a shift (also the body of an update: the whole shift).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ShiftDetails {
    pub name_ar: String,
    pub name_en: String,
    /// Local Saudi time `HH:MM`.
    pub start_time: String,
    /// Local Saudi time `HH:MM`; at or before `start_time` = the shift ends the next day.
    pub end_time: String,
    /// 0–240: late arrival / early leave within it is not counted.
    pub grace_minutes: i32,
    /// ISO weekdays (1 = Monday … 7 = Sunday) the shift works.
    pub work_days: Vec<u8>,
    /// The shift of every employee without an assignment (one per company; setting it moves it).
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Shift {
    pub id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// `HH:MM`, local Saudi time.
    pub start_time: String,
    /// `HH:MM`, local Saudi time.
    pub end_time: String,
    /// The shift ends the next day.
    pub overnight: bool,
    pub grace_minutes: i32,
    /// ISO weekdays, ascending.
    pub work_days: Vec<u8>,
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShiftList {
    pub items: Vec<Shift>,
}

/// A shift for ONE employee or ONE org unit (with its sub-units).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ShiftAssignmentInput {
    pub shift_id: Uuid,
    pub employee_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub effective_from: CivilDate,
    /// Inclusive; omit for open-ended.
    pub effective_to: Option<CivilDate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShiftAssignment {
    pub id: Uuid,
    pub shift_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    pub effective_from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective_to: Option<CivilDate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShiftAssignmentList {
    pub items: Vec<ShiftAssignment>,
}

/// The assignment list filter (all optional).
#[derive(Debug, Clone, Copy, Default)]
pub struct AssignmentFilter {
    pub employee_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub shift_id: Option<Uuid>,
}

// --- shifts ---------------------------------------------------------------------------------------

/// Needs `time.attendance.read` (any scope). Every listed pattern in the T-0120 shape, by code.
pub async fn list(module: &Attendance, caller: &Caller<'_>) -> Result<ShiftList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    ensure_setup(&mut tx).await?;
    let records = load_records(&mut tx, None).await?;
    tx.commit().await?;
    let items = records
        .iter()
        .filter(|r| !r.is_adhoc)
        .map(to_shift)
        .collect();
    Ok(ShiftList { items })
}

/// The T-0120 shape of a shift: one window on every work day, one grace for both sides, the T-0120
/// punch window. Other settings are kept from `base` (an edit) or the T-0120 values (a new shift).
fn legacy_pattern(
    details: &ShiftDetails,
    start: NaiveTime,
    end: NaiveTime,
    work_days: &[i16],
    base: Option<&PatternRecord>,
) -> Normalized {
    let days: Vec<u8> = work_days
        .iter()
        .filter_map(|d| u8::try_from(*d).ok())
        .collect();
    let mut settings = base.map_or_else(
        || PatternSettings::legacy(details.grace_minutes),
        |b| b.settings,
    );
    settings.late_grace_minutes = details.grace_minutes;
    settings.early_leave_grace_minutes = details.grace_minutes;
    Normalized {
        name_ar: details.name_ar.trim().to_owned(),
        name_en: details.name_en.trim().to_owned(),
        kind: PatternKind::Fixed,
        color: base.map(|b| b.color),
        note: base.and_then(|b| b.note.clone()),
        periods: days
            .iter()
            .map(|d| PeriodRow {
                weekday: *d,
                seq: 1,
                start,
                end,
                unpaid_break_minutes: 0,
            })
            .collect(),
        work_days: days,
        ramadan_periods: base.map(|b| b.ramadan_periods.clone()).unwrap_or_default(),
        settings,
        start,
        end,
    }
}

/// Needs `time.shift.manage` (company-wide). 409 for a code in use. Audited. A default shift made
/// here applies to every day (the T-0120 rule), from tomorrow once a monthly sheet is confirmed;
/// `/v1/time/patterns` dates it from tomorrow.
pub async fn create(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ShiftInput,
) -> Result<Shift, AppError> {
    let mut problems = Vec::new();
    if !is_shift_code(&input.code) {
        problems.push(field_error("code", "INVALID_FORMAT"));
    }
    let d = &input.details();
    let valid = validate(d, &mut problems);
    let Some((start, end, work_days)) = valid.filter(|_| problems.is_empty()) else {
        return Err(AppError::validation(problems));
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let n = legacy_pattern(d, start, end, &work_days, None);
    let flags = RowFlags {
        active: d.active,
        ..RowFlags::default()
    };
    let Some(id) = insert(&mut tx, &input.code, &n, 1, flags).await? else {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "A shift with this code already exists.".to_owned(),
            details: vec![field_error("code", "DUPLICATE")],
        });
    };
    if d.is_default {
        // For every day, as always; but no confirmed day is judged by a new default (T-0149).
        let from = if any_confirmed(&mut tx).await? {
            Some(module.today().succ_opt().ok_or_else(AppError::internal)?)
        } else {
            None
        };
        set_default(&mut tx, id, from).await?;
    }
    let created = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        caller,
        meta,
        SHIFT_CREATE,
        "time_shift",
        created.id,
        None,
        Some(shift_audit(&created)),
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `time.shift.manage` (company-wide). 404 unknown. Audited. T-0144 D4: the new times apply
/// from tomorrow (the days before keep the old version); a default moves from tomorrow; turning a
/// shift off applies from tomorrow.
pub async fn update(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ShiftDetails,
) -> Result<Shift, AppError> {
    let mut problems = Vec::new();
    let valid = validate(input, &mut problems);
    let Some((start, end, work_days)) = valid.filter(|_| problems.is_empty()) else {
        return Err(AppError::validation(problems));
    };
    let today = module.today();
    let tomorrow = today.succ_opt().ok_or_else(AppError::internal)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let base = load_records(&mut tx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    if base.kind != PatternKind::Fixed {
        return Err(invalid("start_time", "OPEN_PATTERN"));
    }
    let n = legacy_pattern(input, start, end, &work_days, Some(&base));
    replace_from(&mut tx, &base, &n, base.color, tomorrow).await?;
    if input.is_default && !base.is_default {
        set_default(&mut tx, id, Some(tomorrow)).await?;
    } else if !input.is_default && base.is_default {
        sqlx::query(
            "UPDATE time_shifts SET is_default = false, default_until = $3 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(today)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("clear default shift"))?;
    }
    if input.active != base.active {
        if input.active {
            guard_reactivation(&mut tx, &base, today).await?;
        }
        sqlx::query(
            "UPDATE time_shifts SET active = $3, deactivated_on = $4 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(input.active)
        .bind((!input.active).then_some(tomorrow))
        .execute(&mut *tx)
        .await
        .map_err(query_failed("switch shift"))?;
    }
    let updated = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        caller,
        meta,
        SHIFT_UPDATE,
        "time_shift",
        id,
        Some(shift_audit(&before)),
        Some(shift_audit(&updated)),
    )
    .await?;
    tx.commit().await?;
    Ok(updated)
}

/// The checked times and work days, or `None` with the problems pushed.
fn validate(
    details: &ShiftDetails,
    problems: &mut Vec<kernel::FieldError>,
) -> Option<(NaiveTime, NaiveTime, Vec<i16>)> {
    for (field, value) in [("name_ar", &details.name_ar), ("name_en", &details.name_en)] {
        if !(1..=100).contains(&value.trim().chars().count()) {
            problems.push(field_error(field, "INVALID_VALUE"));
        }
    }
    let start = parse_time(&details.start_time);
    let end = parse_time(&details.end_time);
    if start.is_none() {
        problems.push(field_error("start_time", "INVALID_FORMAT"));
    }
    if end.is_none() {
        problems.push(field_error("end_time", "INVALID_FORMAT"));
    }
    if start.is_some() && start == end {
        problems.push(field_error("end_time", "EQUALS_START_TIME"));
    }
    if !(0..=MAX_GRACE_MINUTES).contains(&details.grace_minutes) {
        problems.push(field_error("grace_minutes", "OUT_OF_RANGE"));
    }
    let mut days: Vec<i16> = details.work_days.iter().map(|d| i16::from(*d)).collect();
    days.sort_unstable();
    days.dedup();
    if days.is_empty()
        || days.len() != details.work_days.len()
        || days.iter().any(|d| !(1..=7).contains(d))
    {
        problems.push(field_error("work_days", "INVALID_VALUE"));
    }
    if details.is_default && !details.active {
        problems.push(field_error("is_default", "INACTIVE_SHIFT"));
    }
    Some((start?, end?, days))
}

/// `HH:MM` (24 h).
pub fn parse_time(text: &str) -> Option<NaiveTime> {
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return None;
    }
    NaiveTime::parse_from_str(text, "%H:%M").ok()
}

pub fn is_shift_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 31
        && bytes[0].is_ascii_uppercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
}

/// A listed pattern in the T-0120 shape (none for ad-hoc / frozen rows).
async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<Shift>, AppError> {
    Ok(load_records(tx, Some(id))
        .await?
        .first()
        .filter(|r| !r.is_adhoc)
        .map(to_shift))
}

fn shift_audit(shift: &Shift) -> Value {
    json!({
        "code": shift.code, "start_time": shift.start_time, "end_time": shift.end_time,
        "grace_minutes": shift.grace_minutes, "work_days": shift.work_days,
        "is_default": shift.is_default, "active": shift.active,
    })
}

fn to_shift(record: &PatternRecord) -> Shift {
    Shift {
        id: record.id,
        code: record.code.clone(),
        name_ar: record.name_ar.clone(),
        name_en: record.name_en.clone(),
        start_time: record.start_time.format("%H:%M").to_string(),
        end_time: record.end_time.format("%H:%M").to_string(),
        overnight: record.end_time <= record.start_time,
        grace_minutes: record.grace_minutes,
        work_days: record.work_days.clone(),
        is_default: record.is_default,
        active: record.active,
    }
}

// --- assignments ----------------------------------------------------------------------------------

/// Needs `time.attendance.read` (any scope). Filtered by employee, org unit and/or shift; newest
/// first. Without a company-wide grant, assignments of one employee are listed only when the
/// caller's grants cover that employee (T-0145: a TEAM / SELF reach limits the rows); org-unit and
/// company assignments (no person) are listed for every holder.
pub async fn list_assignments(
    module: &Attendance,
    caller: &Caller<'_>,
    filter: AssignmentFilter,
) -> Result<ShiftAssignmentList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        assignment_columns!(),
        " FROM time_shift_assignments WHERE tenant_id = $1 AND ($2::uuid IS NULL OR employee_id = $2) \
           AND ($3::uuid IS NULL OR org_unit_id = $3) AND ($4::uuid IS NULL OR shift_id = $4) \
           AND status = 'PUBLISHED' AND shift_id IS NOT NULL \
         ORDER BY effective_from DESC, id LIMIT 1000"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.org_unit_id)
    .bind(filter.shift_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list shift assignments"))?;
    let mut items = rows
        .iter()
        .map(to_assignment)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read shift assignment"))?;
    if !grants.has_all() {
        let mut covered: HashMap<Uuid, bool> = HashMap::new();
        for id in items.iter().filter_map(|item| item.employee_id) {
            if covered.contains_key(&id) {
                continue;
            }
            let ok = match people::directory::subject_of_employee(&mut tx, id).await? {
                Some(subject) => grants.covers(&caller.principal, &Target::Subject(subject)),
                None => false,
            };
            covered.insert(id, ok);
        }
        items.retain(|item| {
            item.employee_id
                .is_none_or(|id| covered.get(&id).copied().unwrap_or(false))
        });
    }
    tx.commit().await?;
    Ok(ShiftAssignmentList { items })
}

/// Needs `time.shift.manage` (company-wide). 400 for an unknown / inactive shift, employee or org
/// unit. Audited.
pub async fn create_assignment(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ShiftAssignmentInput,
) -> Result<ShiftAssignment, AppError> {
    if input.employee_id.is_some() == input.org_unit_id.is_some() {
        return Err(invalid("employee_id", "EMPLOYEE_OR_ORG_UNIT"));
    }
    if input
        .effective_to
        .is_some_and(|to| to.as_naive() < input.effective_from.as_naive())
    {
        return Err(invalid("effective_to", "BEFORE_EFFECTIVE_FROM"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    if !find(&mut tx, input.shift_id)
        .await?
        .is_some_and(|shift| shift.active)
    {
        return Err(invalid("shift_id", "NOT_FOUND"));
    }
    guard_assignment(
        &mut tx,
        input.employee_id,
        input.effective_from.as_naive(),
        input.effective_to.map(|d| d.as_naive()),
    )
    .await?;
    let before = load_book(&mut tx).await?;
    let row = sqlx::query(concat!(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, org_unit_id, effective_from, effective_to) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING ",
        assignment_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.shift_id)
    .bind(input.employee_id)
    .bind(input.org_unit_id)
    .bind(input.effective_from.as_naive())
    .bind(input.effective_to.map(|d| d.as_naive()))
    .fetch_one(&mut *tx)
    .await;
    let row = match row {
        Ok(row) => row,
        Err(error) if is_foreign_key_violation(&error) => {
            return Err(invalid("org_unit_id", "NOT_FOUND"));
        }
        Err(error) => return Err(query_failed("insert shift assignment")(error)),
    };
    let created = to_assignment(&row).map_err(query_failed("read shift assignment"))?;
    // It is effective at once: the waiting requests of a shift it replaces end here (T-0262 S3).
    let requests =
        roster_requests::after_direct_change(module, &mut tx, caller, meta, &before, &created)
            .await?;
    let mut after = assignment_audit(&created);
    after["requests_on_removed_shifts"] = requests;
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_CREATE,
        "time_shift_assignment",
        created.id,
        None,
        Some(after),
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `time.shift.manage` (company-wide). 404 unknown. Audited.
pub async fn delete_assignment(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    let before = load_book(&mut tx).await?;
    let row = sqlx::query(concat!(
        "DELETE FROM time_shift_assignments WHERE tenant_id = $1 AND id = $2 AND shift_id IS NOT NULL RETURNING ",
        assignment_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("delete shift assignment"))?
    .ok_or_else(AppError::not_found)?;
    let deleted = to_assignment(&row).map_err(query_failed("read shift assignment"))?;
    guard_assignment(
        &mut tx,
        deleted.employee_id,
        deleted.effective_from.as_naive(),
        deleted.effective_to.map(|d| d.as_naive()),
    )
    .await?;
    // The days fall back to what stands under it: the waiting requests of a shift that is gone end here.
    let requests =
        roster_requests::after_direct_change(module, &mut tx, caller, meta, &before, &deleted)
            .await?;
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_DELETE,
        "time_shift_assignment",
        id,
        Some(assignment_audit(&deleted)),
        Some(json!({ "requests_on_removed_shifts": requests })),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// 400 for an unknown employee; 409 `SHEET_CONFIRMED` when the assignment covers a confirmed day
/// (T-0149). Without an employee it is about an org unit.
async fn guard_assignment(
    tx: &mut TenantTx,
    employee: Option<Uuid>,
    from: NaiveDate,
    to: Option<NaiveDate>,
) -> Result<(), AppError> {
    let Some(employee) = employee else {
        return refuse_confirmed_days(tx, Affected::Company, from, to).await;
    };
    let facts = people::directory::employee_facts(tx, employee)
        .await?
        .ok_or_else(|| invalid("employee_id", "NOT_FOUND"))?;
    let affected = Affected::Employees(std::slice::from_ref(&facts));
    refuse_confirmed_days(tx, affected, from, to).await
}

fn is_foreign_key_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .is_some_and(|code| code == "23503")
}

fn assignment_audit(assignment: &ShiftAssignment) -> Value {
    json!({
        "shift_id": assignment.shift_id, "employee_id": assignment.employee_id,
        "org_unit_id": assignment.org_unit_id, "effective_from": assignment.effective_from,
        "effective_to": assignment.effective_to,
    })
}

fn to_assignment(row: &sqlx::postgres::PgRow) -> Result<ShiftAssignment, sqlx::Error> {
    let from: NaiveDate = row.try_get("effective_from")?;
    let to: Option<NaiveDate> = row.try_get("effective_to")?;
    Ok(ShiftAssignment {
        id: row.try_get("id")?,
        shift_id: row.try_get("shift_id")?,
        employee_id: row.try_get("employee_id")?,
        org_unit_id: row.try_get("org_unit_id")?,
        effective_from: CivilDate::from_naive(from),
        effective_to: to.map(CivilDate::from_naive),
    })
}

#[allow(clippy::too_many_arguments)]
async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    entity_type: &'static str,
    id: Uuid,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type,
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

// --- resolution (T-0144: see crate::book) --------------------------------------------------------

pub use crate::book::{ShiftBook, load_book};
