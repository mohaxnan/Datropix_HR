//! LOCAL DEMO ONLY: synthetic payroll for the demo company (bin `demo-seed-payroll`), on top of the
//! 40 synthetic employees of `people::demo` (contracts with basic / housing / other) and the leave +
//! attendance seeds. Idempotent (nothing is written when the company already has a payroll run).
//!
//! - a TRANSPORT recurring component (500 SAR) for every active employee from his hire date, and a
//!   PHONE component (150 SAR) for every fifth employee;
//! - the GOSI rate versions (first use);
//! - one run for the previous calendar month for the legal entity with the most employees, with an
//!   overtime entry, a bonus and an advance recovery, CALCULATED (not reviewed: the approval and
//!   the lock stay with a person).

use std::collections::HashMap;
use std::sync::Arc;

use attendance::AbsenceCalendar;
use chrono::{Datelike, Months};
use db::Database;
use kernel::{AppError, SystemClock, TenantContext};
use uuid::Uuid;

use crate::runs::calculate_in;
use crate::{Payroll, ensure_setup, query_failed};

type DemoEntry = (usize, &'static str, &'static str, Option<i64>, Option<i32>);

/// What the seed wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DemoSummary {
    pub components: usize,
    pub runs: usize,
    pub payslips: i32,
    pub net_total: i64,
}

/// Seeds `tenant` (see the module docs).
pub async fn seed_tenant(
    database: &Database,
    calendar: Arc<dyn AbsenceCalendar>,
    tenant: &TenantContext,
) -> Result<DemoSummary, AppError> {
    let module = Payroll::new(database.clone(), Arc::new(SystemClock), calendar, None);
    let today = module.today();
    let this_month = today.with_day(1).ok_or_else(AppError::internal)?;
    let from = this_month
        .checked_sub_months(Months::new(1))
        .ok_or_else(AppError::internal)?;
    let to = this_month.pred_opt().ok_or_else(AppError::internal)?;
    let mut summary = DemoSummary::default();

    let mut tx = database.begin_tenant(tenant).await?;
    ensure_setup(&mut tx).await?;
    let t = *tx.tenant().tenant_id.as_uuid();
    let seeded: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1)")
            .bind(t)
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("check demo payroll"))?;
    let employees = people::directory::active_employees(&mut tx).await?;
    if seeded || employees.is_empty() {
        tx.commit().await?;
        return Ok(summary);
    }
    for (index, employee) in employees.iter().enumerate() {
        let mut components = vec![("TRANSPORT", "بدل نقل", "Transport allowance", 50_000i64)];
        if index % 5 == 0 {
            components.push(("PHONE", "بدل اتصال", "Phone allowance", 15_000));
        }
        for (code, name_ar, name_en, amount) in components {
            sqlx::query(
                "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, \
                 effective_from) VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(t)
            .bind(employee.id)
            .bind(code)
            .bind(name_ar)
            .bind(name_en)
            .bind(amount)
            .bind(employee.hire_date)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("seed demo pay component"))?;
            summary.components += 1;
        }
    }
    // The legal entity with the most employees.
    let mut counts: HashMap<Uuid, usize> = HashMap::new();
    for employee in &employees {
        *counts.entry(employee.legal_entity_id).or_default() += 1;
    }
    let Some(entity) = counts
        .into_iter()
        .max_by_key(|(id, count)| (*count, *id))
        .map(|(id, _)| id)
    else {
        tx.commit().await?;
        return Ok(summary);
    };
    let run_id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) VALUES ($1, $2, $3, $4) \
         RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .bind(from)
    .bind(to)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("seed demo payroll run"))?;
    summary.runs = 1;
    let paid: Vec<Uuid> = employees
        .iter()
        .filter(|e| e.legal_entity_id == entity && e.hire_date <= to)
        .map(|e| e.id)
        .collect();
    // (employee index, kind, code, amount, overtime minutes)
    let entries: [DemoEntry; 4] = [
        (0, "OVERTIME", "OVERTIME", None, Some(240)),
        (1, "OVERTIME", "OVERTIME", None, Some(90)),
        (2, "ADDITION", "BONUS", Some(100_000), None),
        (3, "DEDUCTION", "ADVANCE_RECOVERY", Some(50_000), None),
    ];
    for (index, kind, code, amount, minutes) in entries {
        let Some(employee) = paid.get(index) else {
            continue;
        };
        sqlx::query(
            "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount, overtime_minutes) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(t)
        .bind(run_id)
        .bind(employee)
        .bind(kind)
        .bind(code)
        .bind(amount)
        .bind(minutes)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("seed demo payroll entry"))?;
    }
    let run = calculate_in(&module, &mut tx, run_id).await?;
    summary.payslips = run.employee_count;
    summary.net_total = run.net_total.halalas();
    tx.commit().await?;
    Ok(summary)
}
