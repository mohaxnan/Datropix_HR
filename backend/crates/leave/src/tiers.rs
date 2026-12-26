//! The leaves with pay tiers as they are stored (sick leave, Art. 117), for everyone who counts them:
//! the request, the balance, payroll. The sick year follows from ALL leaves of an employee since his
//! first one ([`law::tier_days`]), so they are read without a date limit and in this place only (T-0228).

use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::law::{self, DayCount, TierDay, TieredLeave};
use crate::query_failed;
use crate::requests::LeaveStatus;

/// A request of a type with pay tiers that counts now, or counted until HR took it back.
#[derive(Debug, Clone)]
pub(crate) struct StoredLeave {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub code: String,
    /// PENDING, APPROVED, or CANCELLED after it had been approved.
    pub status: LeaveStatus,
    pub decided_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub leave: TieredLeave,
}

type Row = (
    Uuid,
    Uuid,
    String,
    String,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    NaiveDate,
    NaiveDate,
    String,
    Option<serde_json::Value>,
);

/// Every such request of `employees`, of every type that has or had tiers, by start date.
pub(crate) async fn stored(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<Vec<StoredLeave>, AppError> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT r.id, r.employee_id, r.leave_type_code, r.status, r.decided_at, r.cancelled_at, r.start_date, \
         r.end_date, t.day_count, t.pay_tiers \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND r.employee_id = ANY($2) \
           AND (r.status IN ('PENDING', 'APPROVED') OR r.cancelled_at IS NOT NULL) \
           AND r.leave_type_code IN (SELECT code FROM leave_types WHERE tenant_id = $1 AND pay_tiers IS NOT NULL) \
         ORDER BY r.start_date, r.end_date, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read leaves with pay tiers"))?;
    rows.into_iter()
        .map(|row| {
            let (id, employee_id, code, status, decided_at, cancelled_at, start, end, count, tiers) =
                row;
            Ok(StoredLeave {
                id,
                employee_id,
                code,
                status: LeaveStatus::from_db(&status).ok_or_else(AppError::internal)?,
                decided_at,
                cancelled_at,
                leave: TieredLeave {
                    start,
                    end,
                    day_count: DayCount::from_db(&count).ok_or_else(AppError::internal)?,
                    tiers: match tiers {
                        Some(value) => {
                            serde_json::from_value(value).map_err(|_| AppError::internal())?
                        }
                        None => Vec::new(),
                    },
                },
            })
        })
        .collect()
}

/// The company's weekend and the holidays that can fall inside the leaves: the CONFIRMED holidays of the whole
/// company (a holiday of chosen places only is not read here yet, T-0254 S4).
pub(crate) struct DaysOff {
    weekend: Vec<u8>,
    holidays: BTreeSet<NaiveDate>,
}

impl DaysOff {
    /// For leaves between these two dates.
    pub async fn read(tx: &mut TenantTx, from: NaiveDate, to: NaiveDate) -> Result<Self, AppError> {
        Ok(DaysOff {
            weekend: tenancy::current_settings(tx).await?.weekend_days,
            holidays: crate::holidays::company_dates(tx, from, to).await?,
        })
    }

    /// For all of `leaves`.
    pub async fn of(tx: &mut TenantTx, leaves: &[StoredLeave]) -> Result<Self, AppError> {
        let from = leaves.iter().map(|stored| stored.leave.start).min();
        let to = leaves.iter().map(|stored| stored.leave.end).max();
        match from.zip(to) {
            Some((from, to)) => DaysOff::read(tx, from, to).await,
            None => Ok(DaysOff {
                weekend: Vec::new(),
                holidays: BTreeSet::new(),
            }),
        }
    }

    pub fn tier_days(&self, leaves: &[TieredLeave]) -> Vec<TierDay> {
        law::tier_days(leaves, &self.weekend, &self.holidays)
    }

    pub fn per_rate(&self, leaves: &[TieredLeave], days: &[TierDay]) -> Vec<law::PayTier> {
        law::per_rate(leaves, days, &self.holidays)
    }

    pub fn tier_days_in(
        &self,
        leaves: &[TieredLeave],
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<law::PayTier> {
        law::tier_days_in(leaves, from, to, &self.weekend, &self.holidays)
    }
}

/// The sick year a day falls in and the days taken in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct YearUse {
    /// The first day; None = no year runs on that day, the next sick day starts one.
    pub first: Option<NaiveDate>,
    pub approved: i64,
    pub pending: i64,
}

/// The sick year of `on` out of the leaves of ONE employee and type. A leave counts from its start date
/// on, with all its days that belong to that year; one that starts after `on` is not counted yet.
pub(crate) fn year_use(stored: &[&StoredLeave], on: NaiveDate, off: &DaysOff) -> YearUse {
    let counting: Vec<&StoredLeave> = stored
        .iter()
        .copied()
        .filter(|one| one.status != LeaveStatus::Cancelled && one.leave.start <= on)
        .collect();
    let leaves: Vec<TieredLeave> = counting.iter().map(|one| one.leave.clone()).collect();
    let days = off.tier_days(&leaves);
    let Some(first) = law::sick_year_on(&days, on) else {
        return YearUse::default();
    };
    let mut used = YearUse {
        first: Some(first),
        ..YearUse::default()
    };
    for day in days.iter().filter(|day| day.year == first) {
        match counting.get(day.leave).map(|one| one.status) {
            Some(LeaveStatus::Approved) => used.approved += 1,
            _ => used.pending += 1,
        }
    }
    used
}
