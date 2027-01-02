//! Which calculated runs are out of date because something was decided after the calculation (T-0290): a penalty, an objection, a
//! leave, a custody charge, a loan, a contract or a recurring pay item. Those decisions never touch a run (many are written by
//! the worker, which must not wait for payroll), so a run says it when it is READ.
//!
//! It only tells the reader, and it may say it once too often: whether the pay really moved is found out when the run is sent
//! ([`crate::inputs`]), which names the people. Missing here, and found there: punches (a running month gets them all day),
//! corrections of attendance, work patterns, and a pay item that was ended or removed.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;

/// The runs among `calculated` with a payslip of somebody whose pay may have moved since.
pub(crate) async fn outdated(
    tx: &mut TenantTx,
    calculated: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    if calculated.is_empty() {
        return Ok(HashSet::new());
    }
    let oldest: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT min(calculated_at) FROM payroll_runs WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(calculated)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find when runs were calculated"))?;
    let Some(since) = oldest else {
        return Ok(HashSet::new());
    };
    let mut changes = discipline::payroll::changed_since(tx, since).await?;
    changes.extend(custody::payroll::changed_since(tx, since).await?);
    changes.extend(loans::payroll::changed_since(tx, since).await?);
    changes.extend(leave::payroll::changed_since(tx, since).await?);
    changes.extend(people::payroll::changed_since(tx, since).await?);
    changes.extend(new_components(tx, since).await?);
    if changes.is_empty() {
        return Ok(HashSet::new());
    }
    let employees: Vec<Uuid> = changes.iter().map(|(employee, ..)| *employee).collect();
    let times: Vec<DateTime<Utc>> = changes.iter().map(|(_, at, _)| *at).collect();
    let days: Vec<NaiveDate> = changes.iter().map(|(.., from)| *from).collect();
    let runs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT r.id FROM payroll_runs r \
         JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         JOIN UNNEST($3::uuid[], $4::timestamptz[], $5::date[]) AS c (employee, at, from_day) \
           ON c.employee = p.employee_id AND c.at > r.calculated_at AND c.from_day <= r.period_end \
         WHERE r.tenant_id = $1 AND r.id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(calculated)
    .bind(&employees)
    .bind(&times)
    .bind(&days)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find runs whose inputs changed"))?;
    Ok(runs.into_iter().collect())
}

async fn new_components(
    tx: &mut TenantTx,
    since: DateTime<Utc>,
) -> Result<Vec<(Uuid, DateTime<Utc>, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT employee_id, created_at, effective_from FROM payroll_pay_components \
         WHERE tenant_id = $1 AND created_at > $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read new pay items of people"))
}
