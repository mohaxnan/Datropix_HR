//! A company with one legal entity and three paid employees, for the tests of the pay group page. Synthetic data only.
#![allow(dead_code)]

pub mod windows;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use audit::RequestMeta;
use chrono::{DateTime, TimeZone, Utc};
use db::testing::TestDb;
use jobs::{Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, FakeClock, TenantContext};
use payroll::Payroll;
use payroll::pay_groups::{PayGroupInput, PayGroupRunInput};
use payroll::run_operations::{self, Operation, RunAction, RunActionHandler};
use payroll::runs::PayrollRun;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
pub const REGISTRY: Registry = Registry::new(&[
    alerts::PERMISSIONS,
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
]);

pub struct World {
    pub db: TestDb,
    pub tenant: TenantContext,
    pub module: Payroll,
    pub owner: Principal,
    pub hr: Principal,
    pub entity: Uuid,
    /// E1, E2, E3: all in the default group at first.
    pub people: Vec<Uuid>,
}

pub fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

pub fn meta() -> RequestMeta {
    RequestMeta::default()
}

/// 11 April 2027: January to March 2027 are over, and nobody has a punch.
fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::new(now()))
}

pub fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2027, 4, 11, 9, 0, 0).unwrap()
}

pub async fn world() -> World {
    world_in(TestDb::create().await).await
}

/// [`world`] in a database that may stand at an earlier migration: everything here is written by SQL.
pub async fn world_in(db: TestDb) -> World {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'منشأة', 'Synthetic Main', '1', '12345') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = Vec::new();
    for (code, wage) in [("E1", 600_000i64), ("E2", 500_000), ("E3", 450_000)] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3, 0)",
        )
        .bind(t)
        .bind(id)
        .bind(wage)
        .execute(&mut *tx)
        .await
        .unwrap();
        people.push(id);
    }
    tx.commit().await.unwrap();
    let module = module(db.app_user());
    World {
        db,
        tenant,
        module,
        owner,
        hr,
        entity,
        people,
    }
}

/// As the api or as the worker.
fn module(pool: &db::Database) -> Payroll {
    let calendar = Arc::new(leave::calendar::LeaveCalendar);
    Payroll::new(pool.clone(), clock(), calendar, None)
}

impl World {
    /// A new company finds commission switched off (T-0280 S3c).
    pub async fn commission_on(&self) {
        let patch = payroll::pay_items::PayItemPatch {
            stopped: Some(false),
            ..Default::default()
        };
        payroll::pay_items::update(
            &self.module,
            &caller(&self.hr),
            &meta(),
            payroll::pay_items::PayItemKind::Allowance,
            "COMMISSION_ALLOWANCE",
            &patch,
        )
        .await
        .unwrap();
    }

    pub async fn default_group(&self) -> Uuid {
        let groups = payroll::pay_groups::list(&self.module, &caller(&self.hr), None)
            .await
            .unwrap();
        groups
            .items
            .iter()
            .find(|group| group.is_default)
            .unwrap()
            .id
    }

    pub async fn link(&self, employee: Uuid, who: &Principal) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        people::directory::seed_user_link(&mut tx, employee, who.membership_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A run of the group, opened by the HR admin.
    pub async fn open(&self, group: Uuid, month: &str) -> Uuid {
        let input = PayGroupRunInput {
            month: month.into(),
            is_trial: false,
        };
        payroll::pay_groups::create_run(&self.module, &caller(&self.hr), &meta(), group, &input)
            .await
            .unwrap()
            .id
    }

    pub async fn calculate(&self, run: Uuid) -> PayrollRun {
        payroll::runs::calculate_run(&self.module, &caller(&self.hr), &meta(), run)
            .await
            .unwrap()
    }

    pub async fn run(&self, run: Uuid) -> PayrollRun {
        payroll::runs::get(&self.module, &caller(&self.hr), run)
            .await
            .unwrap()
    }
}

pub async fn member(w: &World, role: DefaultRole) -> Principal {
    member_with_role(w.db.migrator(), w.db.app_user(), w.tenant, role).await
}

pub async fn group(w: &World, name: &str) -> Uuid {
    let input = PayGroupInput {
        legal_entity_id: w.entity,
        name_ar: name.into(),
        name_en: None,
    };
    payroll::pay_groups::create(&w.module, &caller(&w.owner), &meta(), &input)
        .await
        .unwrap()
        .id
}

/// Calculated, sent by the HR admin, approved by the owner and locked.
pub async fn locked(w: &World, run: Uuid) -> PayrollRun {
    w.calculate(run).await;
    let me = caller(&w.hr);
    payroll::runs::review(&w.module, &me, &meta(), run)
        .await
        .unwrap();
    approve(w, run).await;
    payroll::runs::lock(&w.module, &me, &meta(), run)
        .await
        .unwrap()
}

/// The owner approves the run that was sent.
pub async fn approve(w: &World, run: Uuid) {
    let sent = w.run(run).await;
    let engine = &w.module.attendance.approvals;
    let (owner, id) = (caller(&w.owner), sent.approval_request_id.unwrap());
    let request = approvals::requests::get(engine, &owner, id).await.unwrap();
    let input = DecisionInput {
        decision: Decision::Approve,
        activation: request.request.activation,
        comment: None,
    };
    approvals::requests::decide(engine, &owner, &meta(), id, &input)
        .await
        .unwrap();
    drain(w).await;
}

/// HR asks for the action, and the worker does it with the rights of its own database role.
pub async fn queued(w: &World, action: RunAction, run: Uuid) -> Operation {
    let (by, key) = (caller(&w.hr), Uuid::now_v7());
    let asked = run_operations::start(
        &w.module,
        &by,
        &meta(),
        action,
        run,
        key,
        payroll::runs::Accepts::default(),
    )
    .await
    .unwrap();
    let handler = RunActionHandler {
        module: module(w.db.app_worker()),
        access: Arc::new(RoleAccess),
    };
    let mut registry = jobs::Registry::new();
    registry
        .register_job(action.kind(), handler, jobs::JobOptions::default())
        .unwrap();
    let config = WorkerConfig::new("group-world-actions");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    worker.run_once().await.unwrap();
    run_operations::read(&w.module, &by, asked.id)
        .await
        .unwrap()
}

pub async fn drain(w: &World) {
    let mut registry = jobs::Registry::new();
    let job = payroll::decision::DECISION_JOB;
    registry
        .register_job(
            job.clone(),
            payroll::decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
        approvals::REQUEST_RETURNED,
    ] {
        registry
            .subscribe(event, job.clone(), Retry::UpTo(3))
            .unwrap();
    }
    let config = WorkerConfig::new("group-world");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

#[track_caller]
pub fn refused<T: std::fmt::Debug>(
    answer: Result<T, AppError>,
    code: ErrorCode,
    field: &str,
    detail: &str,
) {
    let error = answer.unwrap_err();
    let found = error
        .details
        .first()
        .map(|d| (d.field.as_str(), d.code.as_str()));
    assert_eq!(
        (error.code, found),
        (code, Some((field, detail))),
        "{error:?}"
    );
}

#[track_caller]
pub fn forbidden<T: std::fmt::Debug>(answer: Result<T, AppError>, what: &str) {
    assert_eq!(answer.unwrap_err().code, ErrorCode::Forbidden, "{what}");
}
