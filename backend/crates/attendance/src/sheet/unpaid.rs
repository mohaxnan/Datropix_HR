//! A sheet confirmed after its run was sent (T-0288 S2d, migration 0172).
//!
//! A run may be sent while its sheet is open: then attendance takes and pays nothing for the people on it. When the sheet takes force,
//! with the confirmation or with the approval of its review, each of them is written beside the version ([`settle`]): the version keeps
//! his days as HR confirmed them, and what they would have changed becomes a difference against "paid in full". HR settles it with a later
//! month as every difference.
//!
//! - His days never count in the salary of their own month any more, also when that run is opened and calculated again. Who wants them
//!   there opens the sheet and confirms it again, which ends the waiting differences.

use std::collections::HashSet;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use super::value::Effect;
use super::{SheetDifferenceCause, SheetOf, Version, reconcile, switches};
use crate::{PayrollLocks, query_failed};

/// Who was paid without the attendance of a sheet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaidWithout {
    pub people: Vec<Uuid>,
    /// No run that was sent took anything from the sheet: it can be opened again.
    pub nothing_taken: bool,
}

/// Writes who was paid without `version`, now that it takes force, and opens the differences of his days. The caller holds the lock of the
/// legal entity.
pub(super) async fn settle(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    (of, month): (SheetOf, NaiveDate),
    version: &Version,
) -> Result<(), AppError> {
    let paid = locks.paid_without(tx, of, month).await?.people;
    if paid.is_empty() || version.left_out {
        return Ok(());
    }
    // Whoever HR left out has no day here; his differences are those of his exclusion.
    let people: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO time_sheet_unpaid_people (tenant_id, version_id, employee_id) \
         SELECT DISTINCT d.tenant_id, d.version_id, d.employee_id FROM time_sheet_days d \
         WHERE d.tenant_id = $1 AND d.version_id = $2 AND d.employee_id = ANY($3) RETURNING employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version.id)
    .bind(&paid)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("store who was paid without a sheet"))?;
    let stated = switches::kept(tx, version.id).await?.unwrap_or_default();
    for employee in people {
        let policy = stated
            .get(&employee)
            .copied()
            .unwrap_or_default()
            .over(version.policy);
        let mut days: Vec<_> = reconcile::confirmed_days(tx, version.id, employee)
            .await?
            .into_iter()
            .collect();
        days.sort_by_key(|(date, _)| *date);
        for (date, day) in days {
            let effect = day.effect(&policy);
            // The leave module took its leave from the salary already.
            let in_full = Effect {
                leave: effect.leave.clone(),
                ..Effect::default()
            };
            if effect != in_full {
                let cause = SheetDifferenceCause::PaidBefore;
                reconcile::open(tx, version.id, (employee, date), &day, cause).await?;
            }
        }
    }
    Ok(())
}

/// The people written beside `version`.
pub(super) async fn people_of(tx: &mut TenantTx, version: Uuid) -> Result<HashSet<Uuid>, AppError> {
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM time_sheet_unpaid_people WHERE tenant_id = $1 AND version_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who was paid without a sheet"))?;
    Ok(people.into_iter().collect())
}
