//! LOCAL DEMO ONLY (scripts/demo-up): seeds SYNTHETIC people data (org units, positions, 40
//! employees with contracts and identity documents) into the demo company, through the `people`
//! crate so identity numbers are encrypted like in the API. Refuses unless `APP_ENV=local`.
//!
//! Environment: `APP_ENV=local`, `DATABASE_URL` (app_user), `SECRETS_LOCAL_KEK_FILE` (the same dev
//! key file the demo api uses), `DEMO_TENANT_ID`. Idempotent (does nothing when the company already
//! has employees). Prints only counts.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use kernel::{TenantContext, TenantId};

#[allow(clippy::print_stderr)]
fn fail(message: &str) -> ExitCode {
    eprintln!("demo-seed-people: {message}");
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
    let (Some(url), Some(key_file), Some(tenant)) = (
        var("DATABASE_URL"),
        var("SECRETS_LOCAL_KEK_FILE"),
        var("DEMO_TENANT_ID"),
    ) else {
        return fail("DATABASE_URL, SECRETS_LOCAL_KEK_FILE and DEMO_TENANT_ID are required");
    };
    let Ok(tenant_id) = uuid::Uuid::try_parse(tenant.trim()) else {
        return fail("DEMO_TENANT_ID is not a UUID");
    };
    let Ok(config) = db::DbConfig::new(url) else {
        return fail("DATABASE_URL is not a valid database URL");
    };
    let Ok(kek) = secrets::LocalKek::from_key_file(&PathBuf::from(key_file)) else {
        return fail("cannot read the local key-encryption key file");
    };
    let keyring = secrets::Keyring::new(Arc::new(kek));
    let Ok(database) = db::Database::connect(&config).await else {
        return fail("cannot connect to the database");
    };
    let tenant = TenantContext {
        tenant_id: TenantId::from_uuid(tenant_id),
    };
    // T-0156: DEMO_EMPLOYEE_COUNT (CI bench only, e.g. 400) — default 40, the demo company.
    let count = match var("DEMO_EMPLOYEE_COUNT").map(|v| v.trim().parse::<usize>()) {
        None => people::demo::DEMO_EMPLOYEES,
        Some(Ok(n)) if (1..=people::demo::MAX_DEMO_EMPLOYEES).contains(&n) => n,
        Some(_) => {
            database.close().await;
            return fail("DEMO_EMPLOYEE_COUNT must be a number from 1 to 2000");
        }
    };
    let result = people::demo::seed_tenant_with(&database, &keyring, &tenant, count).await;
    database.close().await;
    match result {
        Ok(0) => {
            println!("demo people seed: already present (or no legal entity), nothing written");
            ExitCode::SUCCESS
        }
        Ok(created) => {
            println!(
                "demo people seed: {created} synthetic employees with contracts and documents"
            );
            ExitCode::SUCCESS
        }
        Err(error) => fail(&format!("seed failed ({:?})", error.code)),
    }
}
