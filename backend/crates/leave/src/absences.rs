//! Who is on leave (card T-0119, the Today board): APPROVED leave that overlaps a date range, read
//! inside the caller's tenant transaction. The caller checks its own permission and passes the
//! employees it may see; this module never filters by permission itself. A leave of a private type (T-0178 R8) shows
//! as code `private` to everyone in [`overlapping`] (the board is shown to managers and colleagues), and to everyone
//! outside its circle in [`overlapping_for`] (a person's own page, T-0247).

use access::Caller;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::Serialize;
use uuid::Uuid;

use crate::half_day::DayPart;
use crate::law::codes;
use crate::privacy::PrivateLeave;
use crate::query_failed;

/// The most rows one call returns.
pub const MAX_ROWS: i64 = 1000;

/// One approved leave that overlaps the range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Absence {
    pub leave_request_id: Uuid,
    pub employee_id: Uuid,
    pub leave_type_code: String,
    pub start_date: CivilDate,
    pub end_date: CivilDate,
    /// The half of the day, for a half-day leave (T-0253); left out for whole days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_part: Option<DayPart>,
}

/// APPROVED leave overlapping `from..=to` of `employees` (`None` = every employee), by start date. A leave of a private
/// type shows as code `private` to everyone (the board of colleagues).
pub async fn overlapping(
    tx: &mut TenantTx,
    employees: Option<Vec<Uuid>>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Absence>, AppError> {
    let mut rows = read(tx, employees, from, to).await?;
    let private = crate::privacy::private_codes(tx).await?;
    for row in &mut rows {
        if private.contains(&row.leave_type_code) {
            row.leave_type_code = codes::PRIVATE.to_owned();
        }
    }
    Ok(rows)
}

/// [`overlapping`] as `caller` may see it (T-0247): the real type for the employee herself and her circle
/// ([`crate::privacy`]), `private` for everyone else.
pub async fn overlapping_for(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employees: Option<Vec<Uuid>>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Absence>, AppError> {
    let mut rows = read(tx, employees, from, to).await?;
    let mut view = PrivateLeave::load(tx).await?;
    for row in &mut rows {
        if !view
            .shows(tx, caller, row.employee_id, &row.leave_type_code)
            .await?
        {
            row.leave_type_code = codes::PRIVATE.to_owned();
        }
    }
    Ok(rows)
}

async fn read(
    tx: &mut TenantTx,
    employees: Option<Vec<Uuid>>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Absence>, AppError> {
    let rows: Vec<(Uuid, Uuid, String, NaiveDate, NaiveDate, Option<String>)> = sqlx::query_as(
        "SELECT r.id, r.employee_id, r.leave_type_code, r.start_date, r.end_date, r.day_part FROM leave_requests r \
         WHERE r.tenant_id = $1 AND r.status = 'APPROVED' AND r.start_date <= $3 AND r.end_date >= $2 \
           AND ($4::uuid[] IS NULL OR r.employee_id = ANY($4)) \
         ORDER BY r.start_date, r.employee_id, r.id LIMIT $5",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .bind(employees)
    .bind(MAX_ROWS)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list absences"))?;
    Ok(rows
        .into_iter()
        .map(|(id, employee_id, code, start, end, day_part)| Absence {
            leave_request_id: id,
            employee_id,
            leave_type_code: code,
            start_date: CivilDate::from_naive(start),
            end_date: CivilDate::from_naive(end),
            day_part: day_part.as_deref().and_then(DayPart::from_db),
        })
        .collect())
}
