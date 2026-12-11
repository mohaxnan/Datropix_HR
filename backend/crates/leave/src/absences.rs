//! Who is on leave (card T-0119, the Today board): APPROVED leave that overlaps a date range, read
//! inside the caller's tenant transaction. The caller checks its own permission and passes the
//! employees it may see; this module never filters by permission itself.

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::Serialize;
use uuid::Uuid;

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
        "SELECT id, employee_id, leave_type_code, start_date, end_date FROM leave_requests \
         WHERE tenant_id = $1 AND status = 'APPROVED' AND start_date <= $3 AND end_date >= $2 \
           AND ($4::uuid[] IS NULL OR employee_id = ANY($4)) \
         ORDER BY start_date, employee_id, id LIMIT $5",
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
        .map(|(id, employee_id, code, start, end)| Absence {
            leave_request_id: id,
            employee_id,
            leave_type_code: code,
            start_date: CivilDate::from_naive(start),
            end_date: CivilDate::from_naive(end),
        })
        .collect())
}
