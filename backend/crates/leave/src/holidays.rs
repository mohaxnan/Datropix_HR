//! Public holidays: days that are not working days when a WORKING-day leave is counted. Seeded with
//! the Saudi official holidays ([`crate::law::default_holidays`]); the company adds or deletes days
//! (e.g. when an Eid is announced on another date than projected).

use std::collections::BTreeSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::calendar::LeaveCalendar;
use crate::{LEAVE_MANAGE, LEAVE_READ, Leave, ensure_setup, field_error, query_failed};

pub const HOLIDAY_CREATE: Action = Action::new("leave.holiday.create");
pub const HOLIDAY_DELETE: Action = Action::new("leave.holiday.delete");

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Holiday {
    pub id: Uuid,
    pub holiday_date: CivilDate,
    /// e.g. `EID_AL_FITR`, `NATIONAL_DAY`.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HolidayList {
    pub items: Vec<Holiday>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct HolidayInput {
    pub holiday_date: CivilDate,
    /// `^[A-Z][A-Z0-9_]{0,40}$`.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

/// Needs `leave.read` (any scope). The holidays of one Gregorian year.
pub async fn list(leave: &Leave, caller: &Caller<'_>, year: i32) -> Result<HolidayList, AppError> {
    if !(2000..=2100).contains(&year) {
        return Err(AppError::validation(vec![field_error(
            "year",
            "OUT_OF_RANGE",
        )]));
    }
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LEAVE_READ).await?;
    ensure_setup(&mut tx).await?;
    let (from, to) = (
        NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(AppError::internal)?,
        NaiveDate::from_ymd_opt(year, 12, 31).ok_or_else(AppError::internal)?,
    );
    let rows = sqlx::query(
        "SELECT id, holiday_date, code, name_ar, name_en FROM leave_holidays \
         WHERE tenant_id = $1 AND holiday_date BETWEEN $2 AND $3 ORDER BY holiday_date",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list holidays"))?;
    tx.commit().await?;
    let items = rows
        .iter()
        .map(to_holiday)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read holiday"))?;
    Ok(HolidayList { items })
}

/// Needs `leave.manage` (company-wide). 409 when the date already is a holiday. Audited.
pub async fn create(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &HolidayInput,
) -> Result<Holiday, AppError> {
    let mut problems = Vec::new();
    let code_ok = input.code.len() <= 41
        && input
            .code
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_uppercase())
        && input
            .code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    if !code_ok {
        problems.push(field_error("code", "INVALID_FORMAT"));
    }
    for (field, value) in [("name_ar", &input.name_ar), ("name_en", &input.name_en)] {
        if !(1..=100).contains(&value.trim().chars().count()) {
            problems.push(field_error(field, "INVALID_VALUE"));
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let row = sqlx::query(
        "INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en) VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT DO NOTHING RETURNING id, holiday_date, code, name_ar, name_en",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.holiday_date.as_naive())
    .bind(&input.code)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert holiday"))?;
    let Some(row) = row else {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "This date already is a holiday.".to_owned(),
            details: vec![field_error("holiday_date", "DUPLICATE")],
        });
    };
    let created = to_holiday(&row).map_err(query_failed("read holiday"))?;
    // A confirmed day that this changes becomes a difference (T-0149).
    attendance::sheet::holiday_changed(&LeaveCalendar, &mut tx, created.holiday_date.as_naive())
        .await?;
    record(&mut tx, caller, meta, HOLIDAY_CREATE, &created, false).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `leave.manage` (company-wide). 404 for an unknown id. Audited.
pub async fn delete(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    let row = sqlx::query(
        "DELETE FROM leave_holidays WHERE tenant_id = $1 AND id = $2 \
         RETURNING id, holiday_date, code, name_ar, name_en",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("delete holiday"))?
    .ok_or_else(AppError::not_found)?;
    let deleted = to_holiday(&row).map_err(query_failed("read holiday"))?;
    attendance::sheet::holiday_changed(&LeaveCalendar, &mut tx, deleted.holiday_date.as_naive())
        .await?;
    record(&mut tx, caller, meta, HOLIDAY_DELETE, &deleted, true).await?;
    tx.commit().await?;
    Ok(())
}

/// The company's official holidays between `from` and `to` (inclusive), for other modules' legal
/// deadlines ("official holidays not counted", e.g. discipline objections, T-0142). Read only: the
/// list is seeded by [`crate::ensure_setup`] on the first use of leave (or of discipline).
pub async fn official_between(
    tx: &mut TenantTx,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeSet<NaiveDate>, AppError> {
    dates_between(tx, from, to).await
}

/// The holiday dates between `from` and `to` (inclusive).
pub(crate) async fn dates_between(
    tx: &mut TenantTx,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeSet<NaiveDate>, AppError> {
    let dates: Vec<NaiveDate> = sqlx::query_scalar(
        "SELECT holiday_date FROM leave_holidays WHERE tenant_id = $1 AND holiday_date BETWEEN $2 AND $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read holidays"))?;
    Ok(dates.into_iter().collect())
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    holiday: &Holiday,
    deleted: bool,
) -> Result<(), AppError> {
    let value = json!({ "holiday_date": holiday.holiday_date, "code": holiday.code });
    let (before, after) = if deleted {
        (Some(value), None)
    } else {
        (None, Some(value))
    };
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "leave_holiday",
            entity_id: Some(holiday.id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

fn to_holiday(row: &sqlx::postgres::PgRow) -> Result<Holiday, sqlx::Error> {
    let date: NaiveDate = row.try_get("holiday_date")?;
    Ok(Holiday {
        id: row.try_get("id")?,
        holiday_date: CivilDate::from_naive(date),
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
    })
}
