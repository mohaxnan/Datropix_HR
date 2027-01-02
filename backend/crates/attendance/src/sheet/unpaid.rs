//! A sheet confirmed after its run was sent (T-0288 S2d, migration 0172).
//!
//! A run may be sent while its sheet is open: then attendance takes and pays nothing for the people on it. When the sheet takes force,
//! with the confirmation or with the approval of its review, each of them is written beside the version ([`settle`]): the version keeps
//! his days as HR confirmed them, and what they would have changed becomes a difference against what was paid: the day in full, or the leave the run counted on it. HR settles it with a later
//! month as every difference.
//!
//! - His days never count in the salary of their own month any more, also when that run is opened and calculated again. Who wants them
//!   there opens the sheet and confirms it again, which ends the waiting differences.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use super::{SheetOf, Version, reconcile, stored_sheet, switches};
use crate::{AbsenceCalendar, PayrollLocks, query_failed};

/// Somebody whose run was sent without the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaidPerson {
    pub employee: Uuid,
    /// The run was locked: it counted the leave of that time. None: it was sent and is not locked yet, and the lock refuses a run that does
    /// not count the leave of today.
    pub locked_at: Option<DateTime<Utc>>,
}

/// Who was paid without the attendance of a sheet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaidWithout {
    pub people: Vec<PaidPerson>,
    /// No run that was sent took anything from the sheet: it can be opened again.
    pub nothing_taken: bool,
}

/// Writes who was paid without `version`, now that it takes force, and opens the differences of his days: against a day paid in full, or
/// against the leave his run counted on it. The caller holds the lock of the legal entity.
pub(super) async fn settle(
    (calendar, locks): (&dyn AbsenceCalendar, &dyn PayrollLocks),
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
    .bind(paid.iter().map(|one| one.employee).collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("store who was paid without a sheet"))?;
    let stated = switches::kept(tx, version.id).await?.unwrap_or_default();
    let waiting = reconcile::waiting_days(tx, version.id, &people).await?;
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
        let (Some((first, _)), Some((last, _))) = (days.first(), days.last()) else {
            continue;
        };
        let span = (*first, *last);
        let run = paid.iter().find(|one| one.employee == employee);
        let counted = match run.and_then(|run| run.locked_at) {
            Some(at) => calendar.leave_in_force(tx, &[employee], span, at).await?,
            None => {
                calendar
                    .approved_leave(tx, &[employee], span.0, span.1)
                    .await?
            }
        };
        for (date, confirmed) in days {
            // A fact that came while the sheet was in review waits already: this difference takes its place.
            let waits = waiting.get(&(employee, date));
            let day = waits.map_or(&confirmed, |(_, day)| day);
            let paid = day.leave_alone(date, &counted);
            let was = paid.as_ref().map(|day| day.effect(&policy));
            let moved = day.effect(&policy) != was.unwrap_or_default();
            if let Some((id, _)) = waits {
                reconcile::end(tx, *id).await?;
            }
            if moved || waits.is_some() {
                reconcile::paid_before(
                    tx,
                    version.id,
                    (employee, date),
                    (paid.as_ref(), day),
                    !moved,
                )
                .await?;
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

/// Payroll calls it in the transaction that locks a run, after the lock: its leave is final now. Those of `people` whose sheet of `month`
/// was confirmed after the run was sent are measured against it ([`reconcile::paid_at_lock`]). Not for a run that was opened again: it
/// leaves every day with a difference to that difference ([`super::answered_days`]).
pub async fn run_locked(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    month: NaiveDate,
    people: &[Uuid],
) -> Result<(), AppError> {
    type Row = (Uuid, Option<Uuid>, Uuid);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.legal_entity_id, s.pay_group_id, u.employee_id FROM time_sheet_unpaid_people u \
         JOIN time_sheets s ON s.tenant_id = u.tenant_id AND s.current_version_id = u.version_id \
         WHERE u.tenant_id = $1 AND s.month = $2 AND u.employee_id = ANY($3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month)
    .bind(people)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed(
        "read which sheets took force before a run was locked",
    ))?;
    let mut sheets: BTreeMap<SheetOf, Vec<Uuid>> = BTreeMap::new();
    for (entity, group, employee) in rows {
        let of = SheetOf { entity, group };
        sheets.entry(of).or_default().push(employee);
    }
    for (of, people) in sheets {
        reconcile::lock_entity(tx, of.entity, true).await?;
        let stored = stored_sheet(tx, of, month).await?;
        if let Some(version) = stored.and_then(|stored| stored.version) {
            reconcile::paid_at_lock(calendar, tx, &version, &people).await?;
        }
    }
    Ok(())
}

/// The people written beside each of `versions`, by version and person, with the overtime the version accepted for them: their run does not
/// pay it.
pub async fn paid_without_of(
    tx: &mut TenantTx,
    versions: &[Uuid],
) -> Result<HashMap<(Uuid, Uuid), i64>, AppError> {
    let people: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT u.version_id, u.employee_id, COALESCE(sum(d.overtime_accepted_minutes), 0)::bigint FROM time_sheet_unpaid_people u \
         LEFT JOIN time_sheet_days d ON d.tenant_id = u.tenant_id AND d.version_id = u.version_id AND d.employee_id = u.employee_id \
         WHERE u.tenant_id = $1 AND u.version_id = ANY($2) GROUP BY u.version_id, u.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(versions)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who was paid without some sheets"))?;
    Ok(people
        .into_iter()
        .map(|(version, employee, overtime)| ((version, employee), overtime))
        .collect())
}
