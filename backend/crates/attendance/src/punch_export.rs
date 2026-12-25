//! The punches of one employee for a data-subject request (access / copy, PDPL; card T-0242 slice 4, security
//! S4-4): every punch with its place verdict, and the coordinates still kept for it (`time_punch_positions`, only
//! punches outside every fence, until the retention job deletes them). Read in the caller's tenant transaction and
//! filtered by the employee: nothing of another employee or company. The privacy center's export (spec ux/04 §1)
//! composes it; the caller checks the right and the identity of the requester.

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::Serialize;
use uuid::Uuid;

use crate::query_failed;

/// One punch as the data file shows it. Codes are the stored ones (`IN` / `OUT`, `MANUAL` / `IMPORT` / `SELF_WEB` /
/// `SELF_MOBILE`, `INSIDE` / `OUTSIDE` / `NOT_CHECKED`); coordinates are the stored 4-decimal text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PunchExportRow {
    pub punch_id: Uuid,
    pub punched_at: Timestamp,
    pub direction: String,
    pub source: String,
    /// NULL on punches before T-0242 reads NOT_CHECKED.
    pub location_verdict: String,
    pub work_location_id: Option<Uuid>,
    pub distance_m: Option<i32>,
    pub accuracy_m: Option<i32>,
    pub flags: Vec<String>,
    /// The kept position, if any (deleted after its retention unless held).
    pub latitude: Option<String>,
    pub longitude: Option<String>,
}

const EMPLOYEE_PUNCHES: &str = "SELECT t.id, t.punched_at, t.direction, t.source, \
       COALESCE(t.location_verdict, 'NOT_CHECKED'), t.work_location_id, t.distance_m, t.accuracy_m, \
       COALESCE(t.flags, '{}'::text[]), p.latitude::text, p.longitude::text \
     FROM time_punches t \
     LEFT JOIN time_punch_positions p ON p.tenant_id = t.tenant_id AND p.punch_id = t.id \
     WHERE t.tenant_id = $1 AND t.employee_id = $2 \
     ORDER BY t.punched_at, t.id";

type Row = (
    Uuid,
    DateTime<Utc>,
    String,
    String,
    String,
    Option<Uuid>,
    Option<i32>,
    Option<i32>,
    Vec<String>,
    Option<String>,
    Option<String>,
);

/// Every punch of `employee_id` in the transaction's company, oldest first, with the positions still kept.
pub async fn employee_punches(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<PunchExportRow>, AppError> {
    let rows: Vec<Row> = sqlx::query_as(EMPLOYEE_PUNCHES)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read punches for a data-subject export"))?;
    Ok(rows
        .into_iter()
        .map(
            |(
                punch_id,
                punched_at,
                direction,
                source,
                location_verdict,
                work_location_id,
                distance_m,
                accuracy_m,
                flags,
                latitude,
                longitude,
            )| PunchExportRow {
                punch_id,
                punched_at: punched_at.into(),
                direction,
                source,
                location_verdict,
                work_location_id,
                distance_m,
                accuracy_m,
                flags,
                latitude,
                longitude,
            },
        )
        .collect())
}
