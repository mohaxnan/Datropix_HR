//! LOCAL DEMO ONLY (scripts/demo-up): seeds SYNTHETIC leave data into the demo company (T-0118)
//! after `demo-seed-people`: links the two demo users to employees, opening balances for every
//! employee, past approved leave and two PENDING requests through the approvals engine. Refuses
//! unless `APP_ENV=local`.
//!
//! Environment: `APP_ENV=local`, `DATABASE_URL` (app_user), `DEMO_TENANT_ID`, `DEMO_ADMIN_USER_ID`,
//! `DEMO_EMPLOYEE_USER_ID` (the fixed ids of infra/docker/demo/seed.sql); optional
//! `DEMO_MANAGER_USER_ID` (the line manager linked to the top manager, T-0132). Idempotent.
//! Prints only counts.

use std::process::ExitCode;

use kernel::{TenantContext, TenantId};

#[allow(clippy::print_stderr)]
fn fail(message: &str) -> ExitCode {
    eprintln!("demo-seed-leave: {message}");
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
    let uuid = |name: &str| var(name).and_then(|value| uuid::Uuid::try_parse(value.trim()).ok());
    let (Some(url), Some(tenant_id), Some(admin), Some(employee)) = (
        var("DATABASE_URL"),
        uuid("DEMO_TENANT_ID"),
        uuid("DEMO_ADMIN_USER_ID"),
        uuid("DEMO_EMPLOYEE_USER_ID"),
    ) else {
        return fail(
            "DATABASE_URL, DEMO_TENANT_ID, DEMO_ADMIN_USER_ID and DEMO_EMPLOYEE_USER_ID (UUIDs) are required",
        );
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
    // Optional (T-0132): the line manager demo user, linked to the top manager instead of the admin.
    let manager = uuid("DEMO_MANAGER_USER_ID");
    let result = leave::demo::seed_tenant(&database, &tenant, admin, employee, manager).await;
    database.close().await;
    match result {
        Ok(summary) => {
            println!(
                "demo leave seed: {} balances, {} past requests, {} pending requests",
                summary.balances, summary.past_requests, summary.pending_requests
            );
            ExitCode::SUCCESS
        }
        Err(error) => fail(&format!("seed failed ({:?})", error.code)),
    }
}
