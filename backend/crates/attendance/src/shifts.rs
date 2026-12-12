//! Shifts and shift assignments. An employee's shift on a date: his own assignment covering the
//! date, else the assignment of his org unit or the nearest unit above it, else the company's
//! default shift (the latest `effective_from` wins among assignments of the same level). Shifts are
//! edited in place: the attendance of past days is computed with the shift as it is now (card
//! T-0120 D5; versioned shifts are a follow-up).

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

use crate::compute::ShiftRule;
use crate::{
    ATTENDANCE_READ, Attendance, SHIFT_MANAGE, ensure_setup, field_error, invalid, query_failed,
};

pub const SHIFT_CREATE: Action = Action::new("time.shift.create");
pub const SHIFT_UPDATE: Action = Action::new("time.shift.update");
pub const ASSIGNMENT_CREATE: Action = Action::new("time.shift_assignment.create");
pub const ASSIGNMENT_DELETE: Action = Action::new("time.shift_assignment.delete");
/// Longest grace (minutes).
pub const MAX_GRACE_MINUTES: i32 = 240;

macro_rules! shift_columns {
    () => {
        "id, code, name_ar, name_en, start_time, end_time, grace_minutes, work_days, is_default, active"
    };
}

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

/// Needs `time.attendance.read` (any scope). Every shift, by code.
pub async fn list(module: &Attendance, caller: &Caller<'_>) -> Result<ShiftList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    ensure_setup(&mut tx).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        shift_columns!(),
        " FROM time_shifts WHERE tenant_id = $1 ORDER BY code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list shifts"))?;
    tx.commit().await?;
    let items = rows
        .iter()
        .map(to_shift)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read shift"))?;
    Ok(ShiftList { items })
}

/// Needs `time.shift.manage` (company-wide). 409 for a code in use. Audited.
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
    if d.is_default {
        clear_default(&mut tx, None).await?;
    }
    let row = sqlx::query(concat!(
        "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, grace_minutes, work_days, \
         is_default, active) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (tenant_id, code) DO NOTHING \
         RETURNING ",
        shift_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(d.name_ar.trim())
    .bind(d.name_en.trim())
    .bind(start)
    .bind(end)
    .bind(d.grace_minutes)
    .bind(&work_days)
    .bind(d.is_default)
    .bind(d.active)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert shift"))?;
    let Some(row) = row else {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "A shift with this code already exists.".to_owned(),
            details: vec![field_error("code", "DUPLICATE")],
        });
    };
    let created = to_shift(&row).map_err(query_failed("read shift"))?;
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

/// Needs `time.shift.manage` (company-wide). Replaces the editable fields. 404 unknown. Audited.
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
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if input.is_default {
        clear_default(&mut tx, Some(id)).await?;
    }
    let row = sqlx::query(concat!(
        "UPDATE time_shifts SET name_ar = $3, name_en = $4, start_time = $5, end_time = $6, grace_minutes = $7, \
         work_days = $8, is_default = $9, active = $10 WHERE tenant_id = $1 AND id = $2 RETURNING ",
        shift_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(start)
    .bind(end)
    .bind(input.grace_minutes)
    .bind(&work_days)
    .bind(input.is_default)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("update shift"))?;
    let updated = to_shift(&row).map_err(query_failed("read shift"))?;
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

async fn clear_default(tx: &mut TenantTx, keep: Option<Uuid>) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE time_shifts SET is_default = false WHERE tenant_id = $1 AND is_default \
         AND ($2::uuid IS NULL OR id <> $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(keep)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("clear default shift"))?;
    Ok(())
}

async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<Shift>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        shift_columns!(),
        " FROM time_shifts WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find shift"))?;
    row.as_ref()
        .map(to_shift)
        .transpose()
        .map_err(query_failed("read shift"))
}

fn shift_audit(shift: &Shift) -> Value {
    json!({
        "code": shift.code, "start_time": shift.start_time, "end_time": shift.end_time,
        "grace_minutes": shift.grace_minutes, "work_days": shift.work_days,
        "is_default": shift.is_default, "active": shift.active,
    })
}

fn to_shift(row: &sqlx::postgres::PgRow) -> Result<Shift, sqlx::Error> {
    let start: NaiveTime = row.try_get("start_time")?;
    let end: NaiveTime = row.try_get("end_time")?;
    let days: Vec<i16> = row.try_get("work_days")?;
    let mut work_days: Vec<u8> = days
        .into_iter()
        .filter_map(|d| u8::try_from(d).ok())
        .collect();
    work_days.sort_unstable();
    Ok(Shift {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        start_time: start.format("%H:%M").to_string(),
        end_time: end.format("%H:%M").to_string(),
        overnight: end <= start,
        grace_minutes: row.try_get("grace_minutes")?,
        work_days,
        is_default: row.try_get("is_default")?,
        active: row.try_get("active")?,
    })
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
    if let Some(employee) = input.employee_id
        && people::directory::employee_facts(&mut tx, employee)
            .await?
            .is_none()
    {
        return Err(invalid("employee_id", "NOT_FOUND"));
    }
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
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_CREATE,
        "time_shift_assignment",
        created.id,
        None,
        Some(assignment_audit(&created)),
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
    let row = sqlx::query(concat!(
        "DELETE FROM time_shift_assignments WHERE tenant_id = $1 AND id = $2 RETURNING ",
        assignment_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("delete shift assignment"))?
    .ok_or_else(AppError::not_found)?;
    let deleted = to_assignment(&row).map_err(query_failed("read shift assignment"))?;
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_DELETE,
        "time_shift_assignment",
        id,
        Some(assignment_audit(&deleted)),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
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

// --- resolution -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Span {
    shift_id: Uuid,
    from: NaiveDate,
    to: Option<NaiveDate>,
}

impl Span {
    fn covers(&self, date: NaiveDate) -> bool {
        self.from <= date && self.to.is_none_or(|to| date <= to)
    }
}

/// Every active shift and assignment of the company, to resolve many employee-days at once.
#[derive(Debug, Clone, Default)]
pub struct ShiftBook {
    shifts: HashMap<Uuid, ShiftRule>,
    default: Option<Uuid>,
    by_employee: HashMap<Uuid, Vec<Span>>,
    by_unit: HashMap<Uuid, Vec<Span>>,
}

impl ShiftBook {
    /// The shift of an employee (his org unit chain nearest first) on `date`, with its id.
    pub fn shift_for(
        &self,
        employee_id: Uuid,
        org_units: &[Uuid],
        date: NaiveDate,
    ) -> Option<(Uuid, &ShiftRule)> {
        let pick = |spans: Option<&Vec<Span>>| {
            spans?
                .iter()
                .filter(|s| s.covers(date) && self.shifts.contains_key(&s.shift_id))
                .max_by_key(|s| s.from)
                .map(|s| s.shift_id)
        };
        let id = pick(self.by_employee.get(&employee_id))
            .or_else(|| {
                org_units
                    .iter()
                    .find_map(|unit| pick(self.by_unit.get(unit)))
            })
            .or(self.default)?;
        self.shifts.get(&id).map(|rule| (id, rule))
    }

    #[cfg(test)]
    fn insert_for_test(&mut self, id: Uuid, rule: ShiftRule, default: bool) {
        self.shifts.insert(id, rule);
        if default {
            self.default = Some(id);
        }
    }
}

/// Loads the [`ShiftBook`] in the caller's transaction.
pub async fn load_book(tx: &mut TenantTx) -> Result<ShiftBook, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows = sqlx::query(concat!(
        "SELECT ",
        shift_columns!(),
        " FROM time_shifts WHERE tenant_id = $1 AND active"
    ))
    .bind(tenant)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("load shifts"))?;
    let mut book = ShiftBook::default();
    for row in &rows {
        let start: NaiveTime = row
            .try_get("start_time")
            .map_err(query_failed("read shift"))?;
        let end: NaiveTime = row
            .try_get("end_time")
            .map_err(query_failed("read shift"))?;
        let days: Vec<i16> = row
            .try_get("work_days")
            .map_err(query_failed("read shift"))?;
        let grace: i32 = row
            .try_get("grace_minutes")
            .map_err(query_failed("read shift"))?;
        let id: Uuid = row.try_get("id").map_err(query_failed("read shift"))?;
        let is_default: bool = row
            .try_get("is_default")
            .map_err(query_failed("read shift"))?;
        if is_default {
            book.default = Some(id);
        }
        book.shifts.insert(
            id,
            ShiftRule {
                start,
                end,
                grace_minutes: i64::from(grace),
                work_days: days
                    .into_iter()
                    .filter_map(|d| u8::try_from(d).ok())
                    .collect(),
            },
        );
    }
    type Row = (
        Uuid,
        Option<Uuid>,
        Option<Uuid>,
        NaiveDate,
        Option<NaiveDate>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT shift_id, employee_id, org_unit_id, effective_from, effective_to \
             FROM time_shift_assignments WHERE tenant_id = $1",
    )
    .bind(tenant)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("load shift assignments"))?;
    for (shift_id, employee, unit, from, to) in rows {
        let span = Span { shift_id, from, to };
        match (employee, unit) {
            (Some(employee), _) => book.by_employee.entry(employee).or_default().push(span),
            (None, Some(unit)) => book.by_unit.entry(unit).or_default().push(span),
            (None, None) => {}
        }
    }
    Ok(book)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(h: u32) -> ShiftRule {
        ShiftRule {
            start: NaiveTime::from_hms_opt(h, 0, 0).unwrap(),
            end: NaiveTime::from_hms_opt(h + 8, 0, 0).unwrap(),
            grace_minutes: 0,
            work_days: vec![1, 2, 3, 4, 7],
        }
    }

    fn date(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    #[test]
    fn employee_beats_unit_beats_default_and_latest_from_wins() {
        let (default, early, late, newer) = (
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        );
        let (employee, unit, parent) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let mut book = ShiftBook::default();
        book.insert_for_test(default, rule(8), true);
        book.insert_for_test(early, rule(6), false);
        book.insert_for_test(late, rule(12), false);
        book.insert_for_test(newer, rule(9), false);
        let units = [unit, parent];
        assert_eq!(
            book.shift_for(employee, &units, date(11, 1)).unwrap().0,
            default
        );
        book.by_unit.entry(parent).or_default().push(Span {
            shift_id: early,
            from: date(1, 1),
            to: None,
        });
        assert_eq!(
            book.shift_for(employee, &units, date(11, 1)).unwrap().0,
            early
        );
        book.by_employee.entry(employee).or_default().push(Span {
            shift_id: late,
            from: date(11, 1),
            to: Some(date(11, 30)),
        });
        book.by_employee.entry(employee).or_default().push(Span {
            shift_id: newer,
            from: date(11, 15),
            to: None,
        });
        assert_eq!(
            book.shift_for(employee, &units, date(10, 31)).unwrap().0,
            early
        );
        assert_eq!(
            book.shift_for(employee, &units, date(11, 10)).unwrap().0,
            late
        );
        assert_eq!(
            book.shift_for(employee, &units, date(11, 20)).unwrap().0,
            newer
        );
        assert_eq!(
            book.shift_for(employee, &units, date(12, 5)).unwrap().0,
            newer
        );
    }

    #[test]
    fn times_and_codes() {
        assert_eq!(parse_time("08:30"), NaiveTime::from_hms_opt(8, 30, 0));
        assert_eq!(parse_time("8:30"), None);
        assert_eq!(parse_time("24:00"), None);
        assert!(is_shift_code("NIGHT_2"));
        assert!(!is_shift_code("night"));
    }
}
