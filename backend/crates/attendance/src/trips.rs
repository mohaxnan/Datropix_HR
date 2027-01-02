//! The days of approved business trips (T-0270, migration 0169). The trip itself, its request and its amount belong to payroll;
//! here are only its days: no punch is asked for on them, as for somebody who is exempt ([`crate::book`]).
//!
//! A row exists from the approval on and goes when the trip is cancelled. A confirmed sheet stays as it was confirmed: what
//! changed on it becomes a difference HR decides ([`SheetDifferenceCause::BusinessTrip`]).

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use crate::{AbsenceCalendar, query_failed};

/// The trip was approved. Called once per trip, in the transaction that records the approval.
pub async fn add(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    trip_id: Uuid,
    days: FactDays,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(days.employee_id)
    .bind(trip_id)
    .bind(days.from)
    .bind(days.to)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert the days of a business trip"))?;
    changed(calendar, tx, days).await
}

/// The approved trip was cancelled: its days need attendance again.
pub async fn remove(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    trip_id: Uuid,
    days: FactDays,
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM time_trip_days WHERE tenant_id = $1 AND trip_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(trip_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("delete the days of a business trip"))?;
    changed(calendar, tx, days).await
}

async fn changed(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    days: FactDays,
) -> Result<(), AppError> {
    // Boxed: it computes the days again, a large future inside this one.
    Box::pin(fact_changed(
        calendar,
        tx,
        &[days],
        SheetDifferenceCause::BusinessTrip,
    ))
    .await
}

/// (employee, first day, last day) of every approved trip of the company.
pub(crate) async fn all(
    tx: &mut TenantTx,
) -> Result<Vec<(Uuid, NaiveDate, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT employee_id, first_day, last_day FROM time_trip_days WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("load the days of business trips"))
}
