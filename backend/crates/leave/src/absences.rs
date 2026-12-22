//! Who is on leave (card T-0119, the Today board): APPROVED leave that overlaps a date range, read
//! inside the caller's tenant transaction. The caller checks its own permission and passes the
//! employees it may see; this module never filters by permission itself. A leave of a private type (T-0178 R8) shows
//! as code `private` to everyone here: the board is shown to managers and colleagues.

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::Serialize;
use uuid::Uuid;

use crate::law::codes;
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
}

/// APPROVED leave overlapping `from..=to` of `employees` (`None` = every employee), by start date.
pub async fn overlapping(
    tx: &mut TenantTx,
    employees: Option<Vec<Uuid>>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Absence>, AppError> {
    let rows: Vec<(Uuid, Uuid, String, NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT r.id, r.employee_id, CASE WHEN t.private THEN $6 ELSE r.leave_type_code END, r.start_date, r.end_date \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND r.status = 'APPROVED' AND r.start_date <= $3 AND r.end_date >= $2 \
           AND ($4::uuid[] IS NULL OR r.employee_id = ANY($4)) \
         ORDER BY r.start_date, r.employee_id, r.id LIMIT $5",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .bind(employees)
    .bind(MAX_ROWS)
    .bind(codes::PRIVATE)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list absences"))?;
    Ok(rows
        .into_iter()
        .map(|(id, employee_id, code, start, end)| Absence {
            leave_request_id: id,
            employee_id,
            leave_type_code: code,
            start_date: CivilDate::from_naive(start),
            end_date: CivilDate::from_naive(end),
        })
        .collect())
}
