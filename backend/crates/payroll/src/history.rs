//! The pay history of one employee (card T-0168): his payroll months of a calendar year — the
//! one-off entries and the totals of his stored payslip — with the sum of the LOCKED months. Read
//! only: the figures are the stored payslips', nothing is calculated again. It shows what payroll
//! calculated; that a month was paid is what HR recorded (T-0150, [`crate::payments`]).

use access::Caller;
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::entry_files::count_files;
use crate::payments::{self, PayslipPayment};
use crate::runs::{RunEntry, RunStatus, entries_of_employee, use_current_names};
use crate::{Payroll, RUN_READ, invalid, query_failed};

/// The years a caller may ask for.
const YEARS: std::ops::RangeInclusive<i32> = 2000..=2100;

/// The payroll months of one employee in a calendar year (card T-0168).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayHistory {
    pub employee_id: Uuid,
    /// The year answered.
    pub year: i32,
    /// The years that hold data of this employee, newest first.
    pub years: Vec<i32>,
    /// Newest first: every month with a payslip or an entry of this employee, in any status.
    pub months: Vec<PayHistoryMonth>,
    /// The LOCKED months of `months` only.
    pub locked_totals: PayHistoryTotals,
}

/// One payroll month of the employee. Two legal entities in one month are two items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayHistoryMonth {
    pub run_id: Uuid,
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub period_start: CivilDate,
    pub period_end: CivilDate,
    pub status: RunStatus,
    /// As on the run.
    pub needs_recalculation: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub locked_at: Option<Timestamp>,
    /// Null until the run is calculated with this employee in it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payslip: Option<PayHistoryPayslip>,
    /// This employee's one-off entries of the run, oldest first.
    pub entries: Vec<RunEntry>,
    /// Whether this salary was paid, and when (T-0150). Sent for a LOCKED month with a payslip, except one locked
    /// before payments were recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<PayslipPayment>,
}

/// The totals of a stored payslip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayHistoryPayslip {
    pub payslip_id: Uuid,
    pub gross_amount: Money,
    /// Every deduction, the GOSI employee share included.
    pub deduction_amount: Money,
    pub net_amount: Money,
    /// The payslip's warning codes (see Payslip).
    pub warnings: Vec<String>,
}

/// The sum of the LOCKED months of the year.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayHistoryTotals {
    /// Number of LOCKED payslips counted.
    pub months: i64,
    pub gross_amount: Money,
    pub deduction_amount: Money,
    pub net_amount: Money,
}

/// Needs `payroll.run.read`. 404 unknown employee (a former employee keeps his history). Without
/// `year`: the newest year with data, else this year (Saudi time).
pub async fn pay_history(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
    year: Option<i32>,
) -> Result<PayHistory, AppError> {
    if year.is_some_and(|y| !YEARS.contains(&y)) {
        return Err(invalid("year", "OUT_OF_RANGE"));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    people::directory::employee_facts(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let years = years_of(&mut tx, employee_id).await?;
    let year = year
        .or_else(|| years.first().copied())
        .unwrap_or_else(|| module.today().year());
    let mut months = months_of(&mut tx, employee_id, year).await?;
    // As in the run itself (T-0218): overtime priced with another rule asks for a new calculation.
    let calculated: Vec<Uuid> = months
        .iter()
        .filter(|m| m.status == RunStatus::Calculated)
        .map(|m| m.run_id)
        .collect();
    let outdated = crate::overtime::outdated(&mut tx, &calculated).await?;
    for month in &mut months {
        month.needs_recalculation |= outdated.contains(&month.run_id);
    }
    let runs: Vec<Uuid> = months.iter().map(|m| m.run_id).collect();
    let mut paid = payments::of_employee(&mut tx, employee_id, &runs).await?;
    for month in &mut months {
        month.payment = paid.remove(&month.run_id);
    }
    let mut entries = entries_of_employee(&mut tx, &runs, employee_id).await?;
    count_files(&mut tx, &mut entries).await?;
    let open: Vec<Uuid> = months
        .iter()
        .filter(|m| m.status.is_open())
        .map(|m| m.run_id)
        .collect();
    use_current_names(
        &mut tx,
        entries.iter_mut().filter(|e| open.contains(&e.run_id)),
    )
    .await?;
    for entry in entries {
        if let Some(month) = months.iter_mut().find(|m| m.run_id == entry.run_id) {
            month.entries.push(entry);
        }
    }
    tx.commit().await?;
    Ok(PayHistory {
        employee_id,
        year,
        years,
        locked_totals: locked_totals(&months),
        months,
    })
}

async fn years_of(tx: &mut TenantTx, employee_id: Uuid) -> Result<Vec<i32>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT extract(year FROM r.period_start)::int AS year FROM payroll_runs r \
         WHERE r.tenant_id = $1 \
           AND (EXISTS (SELECT 1 FROM payroll_payslips p \
                         WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = $2) \
             OR EXISTS (SELECT 1 FROM payroll_run_entries e \
                         WHERE e.tenant_id = r.tenant_id AND e.run_id = r.id AND e.employee_id = $2)) \
         ORDER BY year DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read pay history years"))
}

async fn months_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
    year: i32,
) -> Result<Vec<PayHistoryMonth>, AppError> {
    let first = |y: i32| NaiveDate::from_ymd_opt(y, 1, 1).ok_or_else(AppError::internal);
    let rows = sqlx::query(
        "SELECT r.id AS run_id, r.legal_entity_id, r.period_start, r.period_end, r.status, \
                r.needs_recalculation, r.locked_at, p.id AS payslip_id, p.gross_amount, \
                p.deduction_amount, p.net_amount, p.warnings \
         FROM payroll_runs r \
         LEFT JOIN payroll_payslips p \
                ON p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = $2 \
         WHERE r.tenant_id = $1 AND r.period_start >= $3 AND r.period_start < $4 \
           AND (p.id IS NOT NULL OR EXISTS (SELECT 1 FROM payroll_run_entries e \
                 WHERE e.tenant_id = r.tenant_id AND e.run_id = r.id AND e.employee_id = $2)) \
         ORDER BY r.period_start DESC, r.id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(first(year)?)
    .bind(first(year + 1)?)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read pay history"))?;
    rows.iter()
        .map(to_month)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode pay history"))
}

fn to_month(row: &sqlx::postgres::PgRow) -> Result<PayHistoryMonth, sqlx::Error> {
    let start: NaiveDate = row.try_get("period_start")?;
    let end: NaiveDate = row.try_get("period_end")?;
    let status: String = row.try_get("status")?;
    let locked_at: Option<DateTime<Utc>> = row.try_get("locked_at")?;
    let payslip_id: Option<Uuid> = row.try_get("payslip_id")?;
    let money = |column: &str| -> Result<Money, sqlx::Error> {
        Ok(Money::from_halalas(row.try_get(column)?))
    };
    let payslip = match payslip_id {
        Some(payslip_id) => Some(PayHistoryPayslip {
            payslip_id,
            gross_amount: money("gross_amount")?,
            deduction_amount: money("deduction_amount")?,
            net_amount: money("net_amount")?,
            warnings: row.try_get("warnings")?,
        }),
        None => None,
    };
    Ok(PayHistoryMonth {
        run_id: row.try_get("run_id")?,
        legal_entity_id: row.try_get("legal_entity_id")?,
        month: format!("{:04}-{:02}", start.year(), start.month()),
        period_start: CivilDate::from_naive(start),
        period_end: CivilDate::from_naive(end),
        status: RunStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown run status".into()))?,
        needs_recalculation: row.try_get("needs_recalculation")?,
        locked_at: locked_at.map(Timestamp::from_datetime),
        payslip,
        entries: Vec::new(),
        payment: None,
    })
}

/// A month that is not LOCKED can still change: it is listed but never counted.
fn locked_totals(months: &[PayHistoryMonth]) -> PayHistoryTotals {
    let locked: Vec<&PayHistoryPayslip> = months
        .iter()
        .filter(|m| m.status == RunStatus::Locked)
        .filter_map(|m| m.payslip.as_ref())
        .collect();
    let sum = |of: fn(&PayHistoryPayslip) -> Money| {
        Money::from_halalas(locked.iter().map(|p| of(p).halalas()).sum())
    };
    PayHistoryTotals {
        months: i64::try_from(locked.len()).unwrap_or(i64::MAX),
        gross_amount: sum(|p| p.gross_amount),
        deduction_amount: sum(|p| p.deduction_amount),
        net_amount: sum(|p| p.net_amount),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(status: RunStatus, net: Option<i64>) -> PayHistoryMonth {
        PayHistoryMonth {
            run_id: Uuid::from_u128(1),
            legal_entity_id: Uuid::from_u128(2),
            month: "2026-11".to_owned(),
            period_start: CivilDate::from_ymd(2026, 11, 1).unwrap(),
            period_end: CivilDate::from_ymd(2026, 11, 30).unwrap(),
            status,
            needs_recalculation: false,
            locked_at: None,
            payslip: net.map(|net| PayHistoryPayslip {
                payslip_id: Uuid::from_u128(3),
                gross_amount: Money::from_halalas(net + 100),
                deduction_amount: Money::from_halalas(100),
                net_amount: Money::from_halalas(net),
                warnings: vec![],
            }),
            entries: vec![],
            payment: None,
        }
    }

    #[test]
    fn only_locked_months_are_counted() {
        let totals = locked_totals(&[
            month(RunStatus::Locked, Some(1_000)),
            month(RunStatus::Locked, Some(2_050)),
            month(RunStatus::Approved, Some(9_999)),
            month(RunStatus::Calculated, Some(9_999)),
            month(RunStatus::Locked, None),
            month(RunStatus::Draft, None),
        ]);
        assert_eq!(totals.months, 2);
        assert_eq!(totals.gross_amount.halalas(), 3_250);
        assert_eq!(totals.deduction_amount.halalas(), 200);
        assert_eq!(totals.net_amount.halalas(), 3_050);
        assert_eq!(locked_totals(&[]).months, 0);
    }
}
