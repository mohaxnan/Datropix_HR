//! LOCAL DEMO ONLY: a synthetic asset catalog for the demo company (bin
//! `demo-seed-custody-discipline`), on top of the synthetic employees of `people::demo`. Idempotent
//! (nothing is written when the company already has an asset). Six assets, four of them assigned
//! (two with the signed form), two in stock.

use chrono::{Duration, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;

/// What the seed wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seeded {
    pub assets: usize,
    pub open_assignments: usize,
}

/// Seeds the catalog and the assignments in the caller's transaction.
pub async fn seed(tx: &mut TenantTx, today: NaiveDate) -> Result<Seeded, AppError> {
    let t = *tx.tenant().tenant_id.as_uuid();
    let seeded: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM custody_assets WHERE tenant_id = $1)")
            .bind(t)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check demo assets"))?;
    let employees = people::directory::active_employees(tx).await?;
    if seeded || employees.len() < 4 {
        return Ok(Seeded::default());
    }
    // (code, category, name, value in halalas, holder index, days ago, signed form)
    let assets = [
        (
            "LT-0001",
            "LAPTOP",
            "Laptop 14\"",
            450_000i64,
            Some(0),
            200,
            true,
        ),
        (
            "PH-0001",
            "PHONE",
            "Smartphone",
            250_000,
            Some(1),
            120,
            false,
        ),
        (
            "CAR-0001",
            "VEHICLE",
            "Sedan (company car)",
            8_500_000,
            Some(2),
            90,
            true,
        ),
        (
            "AC-0001",
            "ACCESS_CARD",
            "Office access card",
            5_000,
            Some(3),
            30,
            false,
        ),
        ("LT-0002", "LAPTOP", "Laptop 15\"", 520_000, None, 0, false),
        (
            "SIM-0001",
            "SIM_CARD",
            "Company SIM card",
            0,
            None,
            0,
            false,
        ),
    ];
    let mut written = Seeded::default();
    for (code, category, name, value, holder, days_ago, signed) in assets {
        let asset: Uuid = sqlx::query_scalar(
            "INSERT INTO custody_assets (tenant_id, asset_code, category, name, value) \
             VALUES ($1, $2, $3, $4, $5) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(category)
        .bind(name)
        .bind(value)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("seed demo asset"))?;
        written.assets += 1;
        let Some(employee) = holder.and_then(|i| employees.get(i)) else {
            continue;
        };
        let assigned_on = (today - Duration::days(days_ago)).max(employee.hire_date);
        sqlx::query(
            "INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out, \
             acknowledged_at, acknowledged_via) \
             VALUES ($1, $2, $3, $4, 'GOOD', CASE WHEN $5::boolean THEN now() END, \
                     CASE WHEN $5::boolean THEN 'SIGNED_FORM' END)",
        )
        .bind(t)
        .bind(asset)
        .bind(employee.id)
        .bind(assigned_on)
        .bind(signed)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed demo assignment"))?;
        sqlx::query(
            "UPDATE custody_assets SET status = 'ASSIGNED' WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t)
        .bind(asset)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("mark demo asset assigned"))?;
        written.open_assignments += 1;
    }
    Ok(written)
}
