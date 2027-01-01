//! LOCAL DEMO ONLY (scripts/demo-up, T-0132): takes the previous month's payroll through its
//! whole life with the REAL services, as the demo people would: the payroll officer
//! (`payroll.demo`) calculates and sends each run for approval, the owner (`tenant.admin`)
//! approves it, the worker applies the decision (the run becomes APPROVED), the payroll officer
//! locks it. Then it opens a DRAFT run for the current month. Payslips of the locked month are
//! what employees see under «قسائم راتبي». Refuses unless `APP_ENV=local`.
//!
//! Runs after `demo-seed-payroll` (components + the calculated run of the largest legal entity);
//! if `employee.demo`'s legal entity has no run for that month, one is created first. Needs the
//! worker running (scripts/demo-up starts it before the seeds): it waits up to
//! `DEMO_WORKER_WAIT_SECONDS` (default 180) for each approval to be applied.
//!
//! Last month's attendance sheet is not confirmed by anybody here, so its runs take attendance live (the
//! company setting, reset afterwards): the current month then waits for its confirmed sheet (T-0149).
//!
//! Environment: `APP_ENV=local`, `DATABASE_URL` (app_user), `DEMO_TENANT_ID`. Idempotent (a
//! locked run is left alone, an existing current-month run is kept). Prints only counts.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use access::{Caller, Principal, RoleAccess};
use api::demo::{EMPLOYEE_USER, OWNER_USER, PAYROLL_USER, membership_of};
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{Datelike, Months, NaiveDate};
use kernel::{AppError, SystemClock, TenantContext, TenantId, UserId};
use payroll::Payroll;
use payroll::runs::{self, PayrollRunInput, RunStatus};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;

#[allow(clippy::print_stderr)]
fn fail(message: &str) -> ExitCode {
    eprintln!("demo-seed-payroll-lock: {message}");
    ExitCode::FAILURE
}

enum SeedError {
    App(AppError),
    Missing(&'static str),
    WorkerNotApplying,
}

impl From<AppError> for SeedError {
    fn from(error: AppError) -> Self {
        SeedError::App(error)
    }
}

impl From<db::DbError> for SeedError {
    fn from(error: db::DbError) -> Self {
        SeedError::App(AppError::from(error))
    }
}

#[derive(Default)]
struct Summary {
    locked: usize,
    drafts: usize,
}

fn caller(tenant: TenantContext, user: Uuid, membership: Uuid) -> Caller<'static> {
    Caller {
        principal: Principal {
            tenant,
            user_id: UserId::from_uuid(user),
            membership_id: membership,
        },
        access: &ACCESS,
    }
}

fn month_of(date: NaiveDate) -> String {
    date.format("%Y-%m").to_string()
}

/// The run of `entity` starting on `period_start`, if any.
async fn run_of(
    database: &db::Database,
    tenant: &TenantContext,
    entity: Uuid,
    period_start: NaiveDate,
) -> Result<Option<Uuid>, SeedError> {
    let mut tx = database.begin_tenant(tenant).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start = $3",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(entity)
    .bind(period_start)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| SeedError::Missing("payroll runs (query failed)"))?;
    tx.commit().await?;
    Ok(id)
}

/// The pay changed since the calculation, or something changed during the check (T-0223): the next
/// turn looks at the run again.
fn check_again(error: &kernel::AppError) -> bool {
    let again = ["INPUTS_CHANGED", "PAYROLL_BUSY"];
    error
        .details
        .iter()
        .any(|d| again.contains(&d.code.as_str()))
}

/// Where payroll takes attendance from, as the owner sets it; None = the default.
async fn set_source(
    database: &db::Database,
    owner: &Caller<'_>,
    value: Option<&str>,
) -> Result<(), SeedError> {
    let change = tenancy::settings::SettingChange {
        key: tenancy::settings::ATTENDANCE_SOURCE.to_owned(),
        value: value.map(Into::into),
    };
    let meta = RequestMeta::default();
    tenancy::settings::update_settings(database, owner, &meta, &[change]).await?;
    Ok(())
}

/// Some run among `runs` is not locked yet.
async fn any_open(module: &Payroll, officer: &Caller<'_>, ids: &[Uuid]) -> Result<bool, SeedError> {
    for run_id in ids {
        if runs::get(module, officer, *run_id).await?.status != RunStatus::Locked {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Moves one run to LOCKED through the services (calculate → review → approve → [worker] → lock).
async fn lock_run(
    module: &Payroll,
    officer: &Caller<'_>,
    owner: &Caller<'_>,
    run_id: Uuid,
    wait: Duration,
) -> Result<(), SeedError> {
    let meta = RequestMeta::default();
    let deadline = Instant::now() + wait;
    loop {
        let run = runs::get(module, officer, run_id).await?;
        match run.status {
            RunStatus::Locked => return Ok(()),
            RunStatus::Skipped => {
                return Err(SeedError::Missing("a payroll run that is not skipped"));
            }
            // T-0168: an entry changed after the calculation (or the run is older than that rule).
            RunStatus::Calculated if run.needs_recalculation => {
                runs::calculate_run(module, officer, &meta, run_id).await?;
            }
            RunStatus::Draft => {
                runs::calculate_run(module, officer, &meta, run_id).await?;
            }
            RunStatus::Calculated => {
                // T-0217: refused and marked when the pay changed since; the next turn calculates.
                match runs::review(module, officer, &meta, run_id).await {
                    Err(error) if check_again(&error) => {}
                    Err(error) => return Err(error.into()),
                    Ok(_) => {}
                }
            }
            RunStatus::Approved => {
                // T-0219: refused when the pay changed since; the run is back to CALCULATED.
                match runs::lock(module, officer, &meta, run_id).await {
                    Err(error) if check_again(&error) => {}
                    Err(error) => return Err(error.into()),
                    Ok(_) => {}
                }
            }
            RunStatus::Reviewed => {
                let request_id = run
                    .approval_request_id
                    .ok_or(SeedError::Missing("approval request of a reviewed run"))?;
                let engine = &module.attendance.approvals;
                let detail = approvals::requests::get(engine, owner, request_id).await?;
                if detail.request.status == RequestStatus::InApproval {
                    let input = DecisionInput {
                        decision: Decision::Approve,
                        activation: detail.request.activation,
                        comment: Some("Synthetic demo approval (scripts/demo-up)".to_owned()),
                    };
                    approvals::requests::decide(engine, owner, &meta, request_id, &input).await?;
                } else if Instant::now() >= deadline {
                    return Err(SeedError::WorkerNotApplying);
                } else {
                    // The worker applies the decision (job payroll.run.decided).
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    }
}

async fn seed(
    database: &db::Database,
    tenant: TenantContext,
    wait: Duration,
) -> Result<Summary, SeedError> {
    let module = Payroll::new(
        database.clone(),
        Arc::new(SystemClock),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    )
    .with_leavers(Arc::new(eos::leavers::KnownLeavers));
    let today = module.today();
    let this_month = today
        .with_day(1)
        .ok_or(SeedError::Missing("first of month"))?;
    let previous = this_month
        .checked_sub_months(Months::new(1))
        .ok_or(SeedError::Missing("previous month"))?;

    let mut tx = database.begin_tenant(&tenant).await?;
    let owner_membership = membership_of(&mut tx, OWNER_USER)
        .await?
        .ok_or(SeedError::Missing("tenant.admin membership"))?;
    let officer_membership = membership_of(&mut tx, PAYROLL_USER)
        .await?
        .ok_or(SeedError::Missing("payroll.demo membership"))?;
    let employee_membership = membership_of(&mut tx, EMPLOYEE_USER).await?;
    let employee_entity: Option<Uuid> = sqlx::query_scalar(
        "SELECT legal_entity_id FROM employees WHERE tenant_id = $1 AND membership_id = $2",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(employee_membership)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| SeedError::Missing("employee.demo record (query failed)"))?;
    let mut previous_runs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND period_start = $2 ORDER BY created_at, id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(previous)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| SeedError::Missing("payroll runs (query failed)"))?;
    tx.commit().await?;

    let officer = caller(tenant, PAYROLL_USER, officer_membership);
    let owner = caller(tenant, OWNER_USER, owner_membership);
    let meta = RequestMeta::default();

    // employee.demo must find a payslip: his legal entity needs a run for the previous month.
    if let Some(entity) = employee_entity
        && run_of(database, &tenant, entity, previous).await?.is_none()
    {
        let input = PayrollRunInput {
            legal_entity_id: entity,
            month: month_of(previous),
        };
        let run = runs::create(&module, &officer, &meta, &input).await?;
        previous_runs.push(run.id);
    }

    let mut summary = Summary::default();
    let live = any_open(&module, &officer, &previous_runs).await?;
    if live {
        set_source(database, &owner, Some("LIVE")).await?;
    }
    for run_id in previous_runs {
        lock_run(&module, &officer, &owner, run_id, wait).await?;
        summary.locked += 1;
    }
    if live {
        set_source(database, &owner, None).await?;
    }

    // One open DRAFT run of the current month for the HR flow.
    if let Some(entity) = employee_entity
        && run_of(database, &tenant, entity, this_month)
            .await?
            .is_none()
    {
        let input = PayrollRunInput {
            legal_entity_id: entity,
            month: month_of(this_month),
        };
        runs::create(&module, &officer, &meta, &input).await?;
        summary.drafts += 1;
    }
    Ok(summary)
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
        var("DEMO_TENANT_ID").and_then(|value| Uuid::try_parse(value.trim()).ok()),
    ) else {
        return fail("DATABASE_URL and DEMO_TENANT_ID (UUID) are required");
    };
    let wait = Duration::from_secs(
        var("DEMO_WORKER_WAIT_SECONDS")
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(180),
    );
    let Ok(config) = db::DbConfig::new(url) else {
        return fail("DATABASE_URL is not a valid database URL");
    };
    let Ok(database) = db::Database::connect(&config).await else {
        return fail("cannot connect to the database");
    };
    let tenant = TenantContext {
        tenant_id: TenantId::from_uuid(tenant_id),
    };
    let result = seed(&database, tenant, wait).await;
    database.close().await;
    match result {
        Ok(summary) => {
            println!(
                "demo payroll lifecycle: {} runs of last month locked, {} draft runs of this month opened",
                summary.locked, summary.drafts
            );
            ExitCode::SUCCESS
        }
        Err(SeedError::App(error)) => fail(&format!("seed failed ({:?})", error.code)),
        Err(SeedError::Missing(what)) => fail(&format!("missing: {what}")),
        Err(SeedError::WorkerNotApplying) => fail(
            "the approval was not applied in time: is the worker running? (infra/docker/demo/.state/worker.log)",
        ),
    }
}
