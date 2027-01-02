//! Which leave a salary took on a day that has a difference (T-0293, q1137-1).
//!
//! One day of leave is taken by exactly one of: the run of its month, a difference, a correction of the payslip. A day with a difference
//! belongs to that difference, whatever HR answered: a run that was opened again and a correction from the data of today count on it the
//! leave the difference is measured against, never the leave of today. A day without one is theirs.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

use super::{SheetDayValue, SheetDifferenceCause, SheetDifferenceStatus, SheetOf, stored_sheet};
use crate::compute::DayStatus;
use crate::query_failed;

/// When the leave of one person's month was taken.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaveTaken {
    /// Oldest first, for a leave without pay: the lock of his run, then each standing correction of his payslip that took other days of it.
    /// Empty while the run is open.
    pub unpaid: Vec<DateTime<Utc>>,
    /// The same for every other leave: what takes pay for it is reduced sick leave.
    pub reduced: Vec<DateTime<Utc>>,
    /// The codes of the types without pay.
    pub unpaid_types: HashSet<String>,
    /// The run was opened again after a lock: it takes no leave that a difference was measured without.
    pub reopened: bool,
}

impl LeaveTaken {
    /// The moments for a leave of type `code`.
    fn of(&self, code: Option<&str>) -> &[DateTime<Utc>] {
        if code.is_some_and(|code| !self.unpaid_types.contains(code)) {
            &self.reduced
        } else {
            &self.unpaid
        }
    }

    /// The last moment a leave of type `code` was taken, up to `until`.
    pub fn until(&self, until: DateTime<Utc>, code: Option<&str>) -> Option<DateTime<Utc>> {
        self.of(code).iter().rev().find(|at| **at <= until).copied()
    }

    /// The moment a difference created at `created` was measured against: the last one before it, else the first.
    pub fn before(&self, created: DateTime<Utc>, code: Option<&str>) -> Option<DateTime<Utc>> {
        self.until(created, code)
            .or_else(|| self.of(code).first().copied())
    }

    pub fn last(&self, code: Option<&str>) -> Option<DateTime<Utc>> {
        self.of(code).last().copied()
    }

    /// The lock of his run; None while it is open.
    pub fn locked_at(&self) -> Option<DateTime<Utc>> {
        self.unpaid.first().copied()
    }
}

/// A day with a difference of a confirmed version that stands, whatever HR answered, when the sheet itself does not say what was paid: a
/// day after its closing day, or of somebody left out of it or paid without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnsweredDay {
    pub employee: Uuid,
    pub date: NaiveDate,
    /// What its first difference is measured against. None = the day was paid in full, but see [`Self::opened_at`].
    pub before: Option<SheetDayValue>,
    /// `before` was measured against the leave his run counted (T-0288 S2d), so None says that it counted none.
    pub measured: bool,
    /// When that difference was opened. A difference from before T-0293 kept nothing of a leave the run took beside it: that leave is the
    /// one in force at [`LeaveTaken::before`] this.
    pub opened_at: DateTime<Utc>,
    /// The day as its last difference has it, and what HR answered.
    pub after: SheetDayValue,
    pub status: SheetDifferenceStatus,
}

impl AnsweredDay {
    /// The leave its difference is measured against, when the row says so.
    pub fn leave_before(&self) -> Option<&str> {
        self.before.as_ref().and_then(leave_of)
    }

    pub fn leave_after(&self) -> Option<&str> {
        leave_of(&self.after)
    }
}

fn leave_of(day: &SheetDayValue) -> Option<&str> {
    (day.status == DayStatus::OnLeave)
        .then_some(day.leave_type_code.as_deref())
        .flatten()
}

/// The days of `employees` with a difference that stands, in whatever state and on whatever sheet: it settles them (T-0294).
pub async fn days_with_difference(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashSet<(Uuid, NaiveDate)>, AppError> {
    let days: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT DISTINCT employee_id, work_date FROM time_sheet_differences \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND status <> 'VOID'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which days have a difference"))?;
    Ok(days.into_iter().collect())
}

/// The days of `employees` that the confirmed sheet `of` of the month judged: a change of them becomes a difference, and what it says is
/// what was paid. None of a sheet HR left out as a whole, nor of somebody it left out. `None` = the sheet is not in force: what it will say
/// is not known (T-0294).
pub async fn days_judged(
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
    employees: &[Uuid],
) -> Result<Option<HashSet<(Uuid, NaiveDate)>>, AppError> {
    let version = stored_sheet(tx, of, month)
        .await?
        .and_then(|stored| stored.version);
    let Some(version) = version else {
        return Ok(None);
    };
    if version.left_out {
        return Ok(Some(HashSet::new()));
    }
    let days: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT employee_id, work_date FROM time_sheet_days \
         WHERE tenant_id = $1 AND version_id = $2 AND employee_id = ANY($3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version.id)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which days a confirmed sheet judged"))?;
    Ok(Some(days.into_iter().collect()))
}

/// The [`AnsweredDay`]s of `employees` behind `version`, by person and day.
pub async fn answered_days(
    tx: &mut TenantTx,
    version: Uuid,
    employees: &[Uuid],
) -> Result<Vec<AnsweredDay>, AppError> {
    let rows = sqlx::query(
        "SELECT d.employee_id, d.work_date, d.status, d.cause, d.day_before, d.day_after, d.created_at \
         FROM time_sheet_differences d \
         WHERE d.tenant_id = $1 AND d.version_id = $2 AND d.employee_id = ANY($3) \
           AND (d.status <> 'VOID' OR d.cause = 'PAID_BEFORE') \
           AND (NOT EXISTS (SELECT 1 FROM time_sheet_days s WHERE s.tenant_id = d.tenant_id AND s.version_id = d.version_id \
                              AND s.employee_id = d.employee_id AND s.work_date = d.work_date) \
                OR EXISTS (SELECT 1 FROM time_sheet_unpaid_people u WHERE u.tenant_id = d.tenant_id AND u.version_id = d.version_id \
                             AND u.employee_id = d.employee_id)) \
         ORDER BY d.employee_id, d.work_date, d.decided_at NULLS LAST, d.created_at, d.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the days with a difference"))?;
    let read = || query_failed("decode a day with a difference");
    let value = |value: Value| serde_json::from_value(value).map_err(|_| AppError::internal());
    let mut found: Vec<AnsweredDay> = Vec::new();
    // Days whose first difference a salary took, or that was settled outside: later ones are measured against that.
    let mut settled: HashSet<(Uuid, NaiveDate)> = HashSet::new();
    let mut standing: HashSet<(Uuid, NaiveDate)> = HashSet::new();
    for row in &rows {
        let employee: Uuid = row.try_get("employee_id").map_err(read())?;
        let date: NaiveDate = row.try_get("work_date").map_err(read())?;
        let status: String = row.try_get("status").map_err(read())?;
        let cause: String = row.try_get("cause").map_err(read())?;
        let before: Option<Value> = row.try_get("day_before").map_err(read())?;
        let status = SheetDifferenceStatus::from_db(&status).ok_or_else(AppError::internal)?;
        let day = AnsweredDay {
            employee,
            date,
            before: before.map(value).transpose()?,
            measured: cause == SheetDifferenceCause::PaidBefore.db_value(),
            opened_at: row.try_get("created_at").map_err(read())?,
            after: value(row.try_get("day_after").map_err(read())?)?,
            status,
        };
        let key = (employee, date);
        if status != SheetDifferenceStatus::Void {
            standing.insert(key);
        }
        match found
            .last_mut()
            .filter(|last| (last.employee, last.date) == key)
        {
            None => found.push(day),
            Some(last) => {
                // What a run paid is measured again when it is locked, so the last of these counts.
                let replaces = if last.measured || day.measured {
                    day.measured && day.opened_at >= last.opened_at
                } else {
                    !settled.contains(&key)
                };
                if replaces {
                    (last.before, last.measured) = (day.before, day.measured);
                    last.opened_at = day.opened_at;
                }
                if status != SheetDifferenceStatus::Void {
                    (last.after, last.status) = (day.after, status);
                }
            }
        }
        if matches!(
            status,
            SheetDifferenceStatus::Added | SheetDifferenceStatus::SettledOutside
        ) {
            settled.insert(key);
        }
    }
    found.retain(|day| standing.contains(&(day.employee, day.date)));
    Ok(found)
}
