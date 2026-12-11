//! LOCAL DEMO ONLY (scripts/demo-up): seeds SYNTHETIC payroll into the demo company (T-0121) after
//! `demo-seed-time`: recurring pay components for every employee and one CALCULATED run of the
//! previous month (approval and lock stay with a person). Refuses unless `APP_ENV=local`.
//!
//! Environment: `APP_ENV=local`, `DATABASE_URL` (app_user), `DEMO_TENANT_ID` (the fixed id of
//! infra/docker/demo/seed.sql). Idempotent. Prints only counts and the run's net total.

use std::process::ExitCode;
use std::sync::Arc;

use kernel::{TenantContext, TenantId};

#[allow(clippy::print_stderr)]
fn fail(message: &str) -> ExitCode {
    eprintln!("demo-seed-payroll: {message}");
    ExitCode::FAILURE
}

#[tokio::main]
#[allow(clippy::print_stdout)]
async fn main() -> ExitCode {
    let var = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
    };
    if var("APP_ENV").as_deref() != Some("local") {
        return fail("refusing: APP_ENV must be local (synthetic demo data only)");
    }
    let (Some(url), Some(tenant_id)) = (
        var("DATABASE_URL"),
        var("DEMO_TENANT_ID").and_then(|value| uuid::Uuid::try_parse(value.trim()).ok()),
    ) else {
        return fail("DATABASE_URL and DEMO_TENANT_ID (UUID) are required");
    };
    let Ok(config) = db::DbConfig::new(url) else {
        return fail("DATABASE_URL is not a valid database URL");
    };
    let Ok(database) = db::Database::connect(&config).await else {
        return fail("cannot connect to the database");
    };
    let tenant = TenantContext {
        tenant_id: TenantId::from_uuid(tenant_id),
    };
    let result =
        payroll::demo::seed_tenant(&database, Arc::new(leave::calendar::LeaveCalendar), &tenant)
            .await;
    database.close().await;
    match result {
        Ok(summary) => {
            println!(
                "demo payroll seed: {} pay components, {} runs, {} payslips, net total {} halalas",
                summary.components, summary.runs, summary.payslips, summary.net_total
            );
            ExitCode::SUCCESS
        }
        Err(error) => fail(&format!("seed failed ({:?})", error.code)),
    }
}
