//! The differences of one leaver, as his final settlement reads and settles them (T-0290). The claim that keeps a pay run and a second
//! decision away is payroll's (`payroll::settlement_differences`); the only final decision stays here, in `time_sheet_differences`.
//!
//! No permission check: the settlement has its own.

use std::collections::BTreeSet;

use audit::{Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::differences::DIFFERENCE_DECIDE;
use super::{SheetDayValue, SheetDifferenceCause, SheetDifferenceStatus, reconcile};
use crate::query_failed;

/// A difference of one person that is not settled: HR has not decided it, or added it to a salary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDifference {
    pub id: Uuid,
    pub entity: Uuid,
    pub date: NaiveDate,
    /// The first day of the month the day belongs to.
    pub month: NaiveDate,
    pub version: Uuid,
    pub cause: SheetDifferenceCause,
    /// When HR added it to a salary; None while nobody decided it.
    pub added_at: Option<DateTime<Utc>>,
    /// Its sheet waits for the approval of the company's chain: nothing measured against it is settled (T-0244 S6).
    pub in_review: bool,
    /// The day as it is now.
    pub after: SheetDayValue,
    pub created_at: DateTime<Utc>,
}

/// Those of `employee`, the oldest day first. Whether a payslip holds one, only payroll knows.
pub async fn open_of_person(
    tx: &mut TenantTx,
    employee: Uuid,
) -> Result<Vec<OpenDifference>, AppError> {
    let rows = sqlx::query(
        "SELECT d.id, s.legal_entity_id, d.work_date, s.month, d.version_id, d.cause, d.day_after, d.created_at, \
                CASE WHEN d.status = 'ADDED' THEN d.decided_at END AS added_at, \
                s.review_pending AND s.current_version_id IS NOT DISTINCT FROM d.version_id AS in_review \
         FROM time_sheet_differences d \
         JOIN time_sheet_versions v ON v.tenant_id = d.tenant_id AND v.id = d.version_id \
         JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id \
         WHERE d.tenant_id = $1 AND d.employee_id = $2 \
           AND (d.status = 'ADDED' OR (d.status = 'PENDING' AND s.current_version_id = d.version_id)) \
         ORDER BY d.work_date, d.created_at, d.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the open differences of a person"))?;
    rows.iter().map(to_open).collect()
}

fn to_open(row: &sqlx::postgres::PgRow) -> Result<OpenDifference, AppError> {
    let read = || query_failed("decode an open difference");
    let cause: String = row.try_get("cause").map_err(read())?;
    let after: Value = row.try_get("day_after").map_err(read())?;
    Ok(OpenDifference {
        id: row.try_get("id").map_err(read())?,
        entity: row.try_get("legal_entity_id").map_err(read())?,
        date: row.try_get("work_date").map_err(read())?,
        month: row.try_get("month").map_err(read())?,
        version: row.try_get("version_id").map_err(read())?,
        cause: SheetDifferenceCause::from_db(&cause).ok_or_else(AppError::internal)?,
        added_at: row.try_get("added_at").map_err(read())?,
        in_review: row.try_get("in_review").map_err(read())?,
        after: serde_json::from_value(after).map_err(|_| AppError::internal())?,
        created_at: row.try_get("created_at").map_err(read())?,
    })
}

/// Is `difference` a difference of `employee`, whatever became of it?
pub async fn is_difference_of(
    tx: &mut TenantTx,
    difference: Uuid,
    employee: Uuid,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_sheet_differences WHERE tenant_id = $1 AND id = $2 AND employee_id = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(difference)
    .bind(employee)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read whose difference it is"))
}

/// Keeps the sheets of `entities` and their differences as they are until the transaction ends: every late fact, decision and
/// reopening waits.
pub async fn hold_sheets(tx: &mut TenantTx, entities: &BTreeSet<Uuid>) -> Result<(), AppError> {
    for entity in entities {
        reconcile::lock_entity(tx, *entity, true).await?;
    }
    Ok(())
}

/// What a confirmed settlement did with one difference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettledDifference {
    pub id: Uuid,
    /// It paid or took it; false = HR left it out.
    pub taken: bool,
    /// Overtime that was accepted of what waited.
    pub accepted: Option<i64>,
    /// 3-300 characters; the employee may see it.
    pub reason: String,
    /// Who chose it, or sent the settlement.
    pub by: Uuid,
}

/// The final decision on the differences of a confirmed settlement. Taken: SETTLED_OUTSIDE. Left out: IGNORED, or SETTLED_OUTSIDE when
/// HR had added it to a salary, for such a one is not ignored any more. The caller holds [`hold_sheets`] and has read them as open in
/// this transaction. Each is audited, without the reason.
pub async fn settle_in_settlement(
    tx: &mut TenantTx,
    employee: Uuid,
    settlement: Uuid,
    settled: &[SettledDifference],
) -> Result<(), AppError> {
    let open = open_of_person(tx, employee).await?;
    for one in settled {
        let found = open
            .iter()
            .find(|open| open.id == one.id && !open.in_review);
        let found = found.ok_or_else(AppError::internal)?;
        let added = found.added_at.is_some();
        let status = if one.taken || added {
            SheetDifferenceStatus::SettledOutside
        } else {
            SheetDifferenceStatus::Ignored
        };
        let mut after = found.after.clone();
        // The day can have changed since the answer: without overtime that waits there is nothing to accept (q1142-2).
        let waits = one.taken && !added && after.overtime_waiting_minutes > 0;
        let accepted = one.accepted.filter(|_| waits);
        if let Some(minutes) = accepted {
            after.accept_overtime(minutes);
        }
        let after = serde_json::to_value(&after).map_err(|_| AppError::internal())?;
        // The decision on an added one stays: who, when and the day (0065).
        let done = sqlx::query(
            "UPDATE time_sheet_differences SET status = $3, settled_sheet_id = NULL, reason = $4, \
                    day_after = CASE WHEN status = 'PENDING' THEN $5 ELSE day_after END, \
                    decided_by_membership_id = CASE WHEN status = 'PENDING' THEN $6 ELSE decided_by_membership_id END, \
                    decided_at = CASE WHEN status = 'PENDING' THEN now() ELSE decided_at END \
             WHERE tenant_id = $1 AND id = $2 AND status IN ('PENDING', 'ADDED')",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(one.id)
        .bind(status.db_value())
        .bind(&one.reason)
        .bind(after)
        .bind(one.by)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("settle a difference in a settlement"))?;
        if done.rows_affected() != 1 {
            return Err(AppError::internal());
        }
        audit::record(
            tx,
            &Actor::System,
            &RequestMeta::default(),
            AuditEvent {
                action: DIFFERENCE_DECIDE,
                entity_type: "time_sheet_difference",
                entity_id: Some(one.id),
                before: None,
                after: Some(json!({
                    "employee_id": employee, "work_date": found.date, "status": status.db_value(),
                    "accepted_minutes": accepted, "eos_settlement_id": settlement,
                })),
            },
        )
        .await?;
    }
    Ok(())
}
