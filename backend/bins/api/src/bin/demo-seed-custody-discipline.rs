//! LOCAL DEMO ONLY (scripts/demo-up): seeds a SYNTHETIC custody catalog and three disciplinary
//! violations into the demo company (T-0124) after `demo-seed-people`: six assets (four assigned)
//! and three APPROVED violations from the seeded table. Then runs the proactive-alert scan once
//! (T-0130), so the demo users find in-app notifications (expiring documents, contract / probation
//! ends, unacknowledged custody) of the seeded data. Refuses unless `APP_ENV=local`.
//!
//! Environment: `APP_ENV=local`, `DATABASE_URL` (app_user), `DEMO_TENANT_ID` (the fixed id of
//! infra/docker/demo/seed.sql). Idempotent. Prints only counts.

use std::process::ExitCode;

use kernel::{Clock, SystemClock, TenantContext, TenantId};

#[allow(clippy::print_stderr)]
fn fail(message: &str) -> ExitCode {
    eprintln!("demo-seed-custody-discipline: {message}");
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
    let now = SystemClock.now();
    let today = approvals::saudi_date(now);
    let result = async {
        let mut tx = database.begin_tenant(&tenant).await?;
        let custody = custody::demo::seed(&mut tx, today).await?;
        let violations = discipline::demo::seed(&mut tx, today).await?
            + discipline::demo::seed_employee_side(&mut tx, today).await?;
        // Idempotent like the job itself (one notification per recipient and alert).
        let scanned = ::today::notify::scan(&mut tx, &[], now).await?;
        tx.commit().await?;
        Ok::<_, kernel::AppError>((custody, violations, scanned))
    }
    .await;
    database.close().await;
    match result {
        Ok((custody, violations, scanned)) => {
            println!(
                "demo custody/discipline seed: {} assets, {} open assignments, {} violations, {} alert notifications",
                custody.assets, custody.open_assignments, violations, scanned.created
            );
            ExitCode::SUCCESS
        }
        Err(error) => fail(&format!("seed failed ({:?})", error.code)),
    }
}
