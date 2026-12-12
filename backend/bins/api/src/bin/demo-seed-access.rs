//! LOCAL DEMO ONLY (scripts/demo-up, T-0132): roles and employee links of the synthetic demo
//! users (`api::demo`). Refuses unless `APP_ENV=local`.
//!
//! - `demo-seed-access roles` (right after infra/docker/demo/seed.sql): the default roles aligned
//!   with the permission registry (`access::roles::sync_system_roles`, audited), the payroll
//!   officer role, every demo user's assignments; then fails if a catalog code reaches nobody.
//! - `demo-seed-access links` (after `demo-seed-leave`): links HR, payroll and the second
//!   employee to synthetic employees.
//!
//! Environment: `APP_ENV=local`, `DATABASE_URL` (app_user), `DEMO_TENANT_ID` (the fixed id of
//! infra/docker/demo/seed.sql). Idempotent. Prints only counts and permission codes.

use std::process::ExitCode;

use kernel::{TenantContext, TenantId};

#[allow(clippy::print_stderr)]
fn fail(message: &str) -> ExitCode {
    eprintln!("demo-seed-access: {message}");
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
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode != "roles" && mode != "links" {
        return fail("usage: demo-seed-access roles|links");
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
    let result: Result<(String, Vec<String>), kernel::AppError> = async {
        let mut tx = database.begin_tenant(&tenant).await?;
        let memberships = api::demo::demo_memberships(&mut tx).await?;
        let outcome = if mode == "roles" {
            let summary = api::demo::seed_roles(&mut tx, &memberships).await?;
            let missing =
                api::demo::unreachable_codes(&mut tx, &api::demo::registry_codes()).await?;
            (
                format!(
                    "demo access seed: {} users, {} roles, {} grants, {} assignments",
                    memberships.len(),
                    summary.roles,
                    summary.grants,
                    summary.assignments
                ),
                missing,
            )
        } else {
            let linked = api::demo::link_people(&mut tx, &memberships).await?;
            (
                format!("demo access seed: {linked} more users linked to employees"),
                Vec::new(),
            )
        };
        tx.commit().await?;
        Ok(outcome)
    }
    .await;
    database.close().await;
    match result {
        Ok((line, missing)) if missing.is_empty() => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Ok((_, missing)) => fail(&format!(
            "catalog permissions no demo user holds (add them to a role in api::demo): {}",
            missing.join(", ")
        )),
        Err(error) => fail(&format!("seed failed ({:?})", error.code)),
    }
}
