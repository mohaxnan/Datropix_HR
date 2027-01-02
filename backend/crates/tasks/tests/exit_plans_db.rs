//! T-0258 slice 1 against a real PostgreSQL (TestDb): the company keeps several exit plans, each leaver
//! gets the one that fits him (else the default, else none), a plan edit reaches only the cases confirmed
//! after it, a cancelled case ends its open tasks, and only `tasks.rule.manage` reads or changes a plan.
//! The exit case itself is the eos module's: here its two events are published as that module does.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{DomainEvent, Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, FakeClock, TenantContext};
use serde_json::{Value, json};
use tasks::exit_plans::{
    ExitPlan, ExitPlanDefaultInput, ExitPlanInput, ExitPlanMatchedBy, ExitPlanStatus,
    ExitPlanStatusInput,
};
use tasks::{NoRecords, Tasks};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    alerts::PERMISSIONS,
    tasks::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    clock: Arc<FakeClock>,
    module: Tasks,
    admin: Principal,
    officer: Principal,
    manager: Principal,
    staff: Principal,
    /// Three employees: the manager, and two people of his team.
    manager_employee: Uuid,
    staff_employee: Uuid,
    other_employee: Uuid,
    officer_role: Uuid,
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let own = [("employee", DataScope::OwnSelf)];
    let manager = member(db.migrator(), db.app_user(), tenant, &own).await;
    let staff = member(db.migrator(), db.app_user(), tenant, &own).await;
    let other = member(db.migrator(), db.app_user(), tenant, &own).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, membership: Uuid| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, membership_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(membership)
    };
    let manager_employee = employee("MGR", manager.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let staff_employee = employee("STAFF", staff.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let other_employee = employee("OTHER", other.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let officer_role: Uuid =
        sqlx::query_scalar("SELECT id FROM roles WHERE tenant_id = $1 AND code = 'hr_officer'")
            .bind(t)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-16 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 16, 9, 0, 0).unwrap(),
    ));
    let module = Tasks::new(db.app_user().clone(), clock.clone(), Arc::new(NoRecords));
    World {
        db,
        tenant,
        clock,
        module,
        admin,
        officer,
        manager,
        staff,
        manager_employee,
        staff_employee,
        other_employee,
        officer_role,
    }
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

/// The (field, code) pairs of a refusal.
fn details(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

fn pair(field: &str, code: &str) -> (String, String) {
    (field.to_owned(), code.to_owned())
}

/// A named list of employees as an employee group.
async fn group(w: &World, name: &str, people: &[Uuid]) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) VALUES ($1, $2, $2, 'STATIC') RETURNING id",
    )
    .bind(t)
    .bind(name)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for person in people {
        sqlx::query(
            "INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) VALUES ($1, $2, $3, 'INCLUDE')",
        )
        .bind(t)
        .bind(id)
        .bind(person)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    id
}

/// Lines that go to the HR officers' pool, one per title.
fn lines(w: &World, titles: &[&str]) -> Value {
    titles
        .iter()
        .map(|title| {
            json!({"title": title, "assignee": {"kind": "ROLE", "role_id": w.officer_role},
                   "due": {"kind": "AFTER_EVENT", "days": 2}})
        })
        .collect()
}

fn input(name: &str, audience: Value, lines: Value, version: Option<i32>) -> ExitPlanInput {
    serde_json::from_value(json!({
        "name_ar": format!("خطة {name}"), "name_en": name, "audience": audience, "lines": lines,
        "version": version
    }))
    .unwrap()
}

async fn create(w: &World, name: &str, audience: Value, titles: &[&str]) -> ExitPlan {
    tasks::exit_plans::create(
        &w.module,
        &caller(&w.admin),
        &meta(),
        &input(name, audience, lines(w, titles), None),
    )
    .await
    .unwrap()
}

async fn set_status(
    w: &World,
    plan: &ExitPlan,
    status: ExitPlanStatus,
) -> Result<ExitPlan, AppError> {
    tasks::exit_plans::set_status(
        &w.module,
        &caller(&w.admin),
        &meta(),
        plan.id,
        &ExitPlanStatusInput {
            status,
            version: plan.version,
        },
    )
    .await
}

async fn set_default(w: &World, plan: &ExitPlan, is_default: bool) -> Result<ExitPlan, AppError> {
    tasks::exit_plans::set_default(
        &w.module,
        &caller(&w.admin),
        &meta(),
        plan.id,
        &ExitPlanDefaultInput {
            is_default,
            version: plan.version,
        },
    )
    .await
}

/// A published plan.
async fn published(w: &World, name: &str, audience: Value, titles: &[&str]) -> ExitPlan {
    let draft = create(w, name, audience, titles).await;
    set_status(w, &draft, ExitPlanStatus::Published)
        .await
        .unwrap()
}

/// Runs the engine until the queue is empty.
async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            tasks::engine::APPLY_JOB,
            tasks::engine::ApplyHandler::new(w.clock.clone()),
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        tasks::engine::RECORD_STATE_CHANGED,
        tasks::engine::TASK_CLOSED,
    ] {
        registry
            .subscribe(event, tasks::engine::APPLY_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let config = WorkerConfig {
        batch_size: 10,
        ..WorkerConfig::new("exit-plans-test")
    };
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..40 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// One exit case as the task engine knows it: its id, its settlement and the leaver.
#[derive(Clone, Copy)]
struct Case {
    id: Uuid,
    settlement: Uuid,
    employee: Uuid,
}

fn case_of(employee: Uuid) -> Case {
    Case {
        id: Uuid::now_v7(),
        settlement: Uuid::now_v7(),
        employee,
    }
}

/// What the eos module publishes when the case is confirmed, or cancelled after that.
async fn announce(w: &World, case: Case, cancelled: bool) {
    let state = if cancelled {
        "EXIT_CANCELLED"
    } else {
        tasks::engine::EXIT_CONFIRMED
    };
    let event = json!({
        "record_type": "EOS_SETTLEMENT", "record_id": case.settlement, "state": state,
        "cancelled": cancelled, "source_ref": case.id, "employee_id": case.employee,
    });
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    jobs::publish(
        &mut tx,
        DomainEvent::new(tasks::engine::RECORD_STATE_CHANGED, event),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    drain(w).await;
}

/// (title, state, closed as) of the tasks of one case, in the order of the plan.
async fn tasks_of(w: &World, case: Case) -> Vec<(String, String, Option<String>)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT title, state, closed_as FROM tasks \
         WHERE tenant_id = $1 AND source_ref = $2 AND record_type = 'EOS_SETTLEMENT' AND record_id = $3 \
           AND subject_employee_id = $4 ORDER BY rule_line",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(case.id)
    .bind(case.settlement)
    .bind(case.employee)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

/// (done, total) of the tasks of the cases, `None` for a case without any.
async fn progress<const N: usize>(w: &World, cases: [Case; N]) -> [Option<(i64, i64)>; N] {
    let ids = cases.map(|case| case.id);
    let found = tasks::runs::progress_of_sources(&w.module, &w.tenant, &ids)
        .await
        .unwrap();
    ids.map(|id| found.get(&id).map(|of| (of.done, of.total)))
}

fn open(title: &str) -> (String, String, Option<String>) {
    (title.to_owned(), "OPEN".to_owned(), None)
}

async fn matched(w: &World, employee: Uuid) -> (Option<Uuid>, Option<ExitPlanMatchedBy>, i32) {
    let found = tasks::exit_plans::matching(&w.module, &caller(&w.admin), employee)
        .await
        .unwrap();
    (
        found.plan.map(|plan| plan.id),
        found.matched_by,
        found.other_matches,
    )
}

/// Card AC S1: two published plans for different groups: each leaver gets his plan's tasks, and an
/// employee in neither gets the default. A plan that names a person beats the plan of his group.
#[tokio::test]
async fn each_leaver_gets_the_plan_that_fits_him_and_the_others_the_default() {
    let w = world().await;
    let drivers = group(&w, "Drivers", &[w.staff_employee]).await;
    let office = group(&w, "Office", &[w.other_employee]).await;
    // Nothing published: nobody has a plan, and an exit opens nothing.
    let draft = create(
        &w,
        "Drivers",
        json!({"group_ids": [drivers]}),
        &["Return the truck"],
    )
    .await;
    assert_eq!(draft.status, ExitPlanStatus::Draft);
    assert_eq!(matched(&w, w.staff_employee).await, (None, None, 0));
    let early = case_of(w.staff_employee);
    announce(&w, early, false).await;
    assert_eq!(tasks_of(&w, early).await, []);

    let for_drivers = set_status(&w, &draft, ExitPlanStatus::Published)
        .await
        .unwrap();
    let for_office = published(
        &w,
        "Office",
        json!({"group_ids": [office]}),
        &["Close the accounts", "Return the laptop"],
    )
    .await;
    let general = published(&w, "General", json!({}), &["General clearance"]).await;
    let general = set_default(&w, &general, true).await.unwrap();
    assert!(general.is_default);

    assert_eq!(
        matched(&w, w.staff_employee).await,
        (Some(for_drivers.id), Some(ExitPlanMatchedBy::Audience), 1)
    );
    assert_eq!(
        matched(&w, w.other_employee).await,
        (Some(for_office.id), Some(ExitPlanMatchedBy::Audience), 1)
    );
    assert_eq!(
        matched(&w, w.manager_employee).await,
        (Some(general.id), Some(ExitPlanMatchedBy::Everyone), 0)
    );

    let (driver, clerk, boss) = (
        case_of(w.staff_employee),
        case_of(w.other_employee),
        case_of(w.manager_employee),
    );
    for case in [driver, clerk, boss] {
        announce(&w, case, false).await;
    }
    assert_eq!(tasks_of(&w, driver).await, [open("Return the truck")]);
    assert_eq!(
        tasks_of(&w, clerk).await,
        [open("Close the accounts"), open("Return the laptop")]
    );
    assert_eq!(tasks_of(&w, boss).await, [open("General clearance")]);
    // The same event again opens nothing more.
    announce(&w, driver, false).await;
    assert_eq!(tasks_of(&w, driver).await, [open("Return the truck")]);

    // A plan that names the driver beats the plan of his group; the default mark does not make the
    // general plan more specific.
    let personal = published(
        &w,
        "Personal",
        json!({"include": [w.staff_employee]}),
        &["Personal handover"],
    )
    .await;
    assert_eq!(
        matched(&w, w.staff_employee).await,
        (Some(personal.id), Some(ExitPlanMatchedBy::Named), 2)
    );
    let again = case_of(w.staff_employee);
    announce(&w, again, false).await;
    assert_eq!(tasks_of(&w, again).await, [open("Personal handover")]);
    // The case that ran on the plan of his group keeps its task.
    assert_eq!(tasks_of(&w, driver).await, [open("Return the truck")]);

    // A default that is not for everyone is still what the others get, marked as the default.
    let general = tasks::exit_plans::update(
        &w.module,
        &caller(&w.admin),
        &meta(),
        general.id,
        &input(
            "General",
            json!({"group_ids": [office]}),
            lines(&w, &["General clearance"]),
            Some(general.version),
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        matched(&w, w.manager_employee).await,
        (Some(general.id), Some(ExitPlanMatchedBy::Default), 0)
    );
    w.db.drop_database().await;
}

/// A plan edit affects the cases confirmed after it; an open case keeps the tasks it has. A cancelled
/// case ends its open tasks and no other case's. A plan taken back is not used.
#[tokio::test]
async fn a_plan_edit_reaches_later_cases_only_and_a_cancelled_case_ends_its_tasks() {
    let w = world().await;
    let plan = published(
        &w,
        "General",
        json!({}),
        &["Collect the badge", "Close access"],
    )
    .await;
    let first = case_of(w.staff_employee);
    announce(&w, first, false).await;
    assert_eq!(
        tasks_of(&w, first).await,
        [open("Collect the badge"), open("Close access")]
    );

    let plan = tasks::exit_plans::update(
        &w.module,
        &caller(&w.admin),
        &meta(),
        plan.id,
        &input(
            "General",
            json!({}),
            lines(&w, &["Exit interview"]),
            Some(plan.version),
        ),
    )
    .await
    .unwrap();
    assert_eq!(plan.status, ExitPlanStatus::Published);
    let second = case_of(w.other_employee);
    announce(&w, second, false).await;
    assert_eq!(tasks_of(&w, second).await, [open("Exit interview")]);
    assert_eq!(
        tasks_of(&w, first).await,
        [open("Collect the badge"), open("Close access")]
    );

    assert_eq!(
        progress(&w, [first, second]).await,
        [Some((0, 2)), Some((0, 1))]
    );

    announce(&w, first, true).await;
    assert_eq!(progress(&w, [first, second]).await, [None, Some((0, 1))]);
    let ended = |title: &str| {
        (
            title.to_owned(),
            "CANCELLED".to_owned(),
            Some("SOURCE_CANCELLED".to_owned()),
        )
    };
    assert_eq!(
        tasks_of(&w, first).await,
        [ended("Collect the badge"), ended("Close access")]
    );
    assert_eq!(tasks_of(&w, second).await, [open("Exit interview")]);

    // Taken back to a draft: the next exit has no plan, and the open case is not touched.
    set_status(&w, &plan, ExitPlanStatus::Draft).await.unwrap();
    assert_eq!(matched(&w, w.manager_employee).await, (None, None, 0));
    let third = case_of(w.manager_employee);
    announce(&w, third, false).await;
    assert_eq!(tasks_of(&w, third).await, []);
    assert_eq!(progress(&w, [third]).await, [None]);
    assert_eq!(tasks_of(&w, second).await, [open("Exit interview")]);
    w.db.drop_database().await;
}

/// Draft, published, archived; one default, always a published plan; a copy is a draft; every change
/// names the version the person saw and is audited.
#[tokio::test]
async fn a_plan_has_a_state_a_default_mark_and_copies() {
    let w = world().await;
    let a = create(&w, "Alpha", json!({}), &["Alpha task"]).await;
    assert_eq!(
        (a.status, a.is_default, a.version),
        (ExitPlanStatus::Draft, false, 1)
    );
    assert_eq!(a.published_at, None);
    let conflict = |error: AppError| {
        assert_eq!(error.code, ErrorCode::Conflict);
        details(&error)
    };

    // A draft is not the default, and a plan does not go to the state it is in.
    assert_eq!(
        conflict(set_default(&w, &a, true).await.unwrap_err()),
        [pair("status", "NOT_PUBLISHED")]
    );
    assert_eq!(
        conflict(set_status(&w, &a, ExitPlanStatus::Draft).await.unwrap_err()),
        [pair("status", "NO_CHANGE")]
    );
    let a = set_status(&w, &a, ExitPlanStatus::Published).await.unwrap();
    assert!(a.published_at.is_some());
    // A stale version is refused on every change.
    let stale = ExitPlan {
        version: a.version - 1,
        ..a.clone()
    };
    for error in [
        set_status(&w, &stale, ExitPlanStatus::Draft)
            .await
            .unwrap_err(),
        set_default(&w, &stale, true).await.unwrap_err(),
        tasks::exit_plans::update(
            &w.module,
            &caller(&w.admin),
            &meta(),
            a.id,
            &input(
                "Alpha",
                json!({}),
                lines(&w, &["Alpha task"]),
                Some(stale.version),
            ),
        )
        .await
        .unwrap_err(),
    ] {
        assert_eq!(conflict(error), [pair("version", "STATE_CHANGED")]);
    }
    let unversioned = tasks::exit_plans::update(
        &w.module,
        &caller(&w.admin),
        &meta(),
        a.id,
        &input("Alpha", json!({}), lines(&w, &["Alpha task"]), None),
    )
    .await
    .unwrap_err();
    assert_eq!(unversioned.code, ErrorCode::ValidationFailed);
    assert_eq!(details(&unversioned), [pair("version", "REQUIRED")]);

    let a = set_default(&w, &a, true).await.unwrap();
    assert_eq!(
        conflict(set_default(&w, &a, true).await.unwrap_err()),
        [pair("is_default", "NO_CHANGE")]
    );
    // A second default takes the mark from the first.
    let b = published(&w, "Beta", json!({}), &["Beta task"]).await;
    let b = set_default(&w, &b, true).await.unwrap();
    let a = tasks::exit_plans::get(&w.module, &caller(&w.admin), a.id)
        .await
        .unwrap();
    assert!(b.is_default && !a.is_default);
    // The default first, then by state and name.
    let copy = tasks::exit_plans::duplicate(&w.module, &caller(&w.admin), &meta(), b.id)
        .await
        .unwrap();
    assert_eq!(
        (copy.status, copy.is_default, copy.name_en.as_str()),
        (ExitPlanStatus::Draft, false, "Copy of Beta")
    );
    assert_eq!(copy.name_ar, "نسخة من خطة Beta");
    assert_eq!((&copy.lines, &copy.audience), (&b.lines, &b.audience));
    assert_ne!(copy.id, b.id);
    let listed: Vec<Uuid> = tasks::exit_plans::list(&w.module, &caller(&w.admin))
        .await
        .unwrap()
        .items
        .iter()
        .map(|plan| plan.id)
        .collect();
    assert_eq!(listed, [b.id, a.id, copy.id]);

    // A plan that leaves PUBLISHED loses the mark; an archived plan is not changed and not published.
    let b = set_status(&w, &b, ExitPlanStatus::Archived).await.unwrap();
    assert_eq!((b.status, b.is_default), (ExitPlanStatus::Archived, false));
    assert_eq!(
        conflict(
            set_status(&w, &b, ExitPlanStatus::Published)
                .await
                .unwrap_err()
        ),
        [pair("status", "ARCHIVED")]
    );
    let archived = tasks::exit_plans::update(
        &w.module,
        &caller(&w.admin),
        &meta(),
        b.id,
        &input(
            "Beta",
            json!({}),
            lines(&w, &["Beta task"]),
            Some(b.version),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(conflict(archived), [pair("status", "ARCHIVED")]);
    let b = set_status(&w, &b, ExitPlanStatus::Draft).await.unwrap();
    assert_eq!(b.status, ExitPlanStatus::Draft);
    // Only Alpha is in use now: it fits everyone.
    assert_eq!(
        matched(&w, w.staff_employee).await,
        (Some(a.id), Some(ExitPlanMatchedBy::Everyone), 0)
    );

    // Every change left one audit row, without a name or a line text.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let audited: Vec<(String, i64)> = sqlx::query_as(
        "SELECT action, count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'tasks.exit_plan.%' \
         GROUP BY action ORDER BY action",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'tasks.exit_plan.%' \
           AND (coalesce(before_data::text, '') || coalesce(after_data::text, '')) ~ '(Alpha|Beta)'",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        audited,
        [
            ("tasks.exit_plan.create".to_owned(), 3),
            ("tasks.exit_plan.set_default".to_owned(), 2),
            ("tasks.exit_plan.set_status".to_owned(), 4),
        ]
    );
    assert_eq!(leaked, 0);
    w.db.drop_database().await;
}

/// What a plan may not hold is refused with every problem at once, and the rules API does not take the
/// exit event: a plan is the only way to give an exit its tasks.
#[tokio::test]
async fn a_plan_refuses_what_it_cannot_run_and_the_rules_leave_the_exit_to_the_plans() {
    let w = world().await;
    let bad = input(
        "Bad",
        json!({"group_ids": [Uuid::now_v7()], "role_codes": ["no_such_role"], "min_service_months": 0}),
        json!([
            {"title": "First", "assignee": {"kind": "SUBJECT_MANAGER"}, "due": {"kind": "AFTER_EVENT", "days": 1}},
            {"title": "Second", "assignee": {"kind": "REQUESTER"}, "due": {"kind": "AFTER_EVENT", "days": 400},
             "after": {"line": 0}, "termination_reasons": ["RESIGNATION"]}
        ]),
        None,
    );
    let error = tasks::exit_plans::create(&w.module, &caller(&w.admin), &meta(), &bad)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let mut found = details(&error);
    found.sort();
    let mut expected = vec![
        pair("audience.min_service_months", "OUT_OF_RANGE"),
        pair("audience.role_codes[0]", "NOT_FOUND"),
        pair("audience.group_ids[0]", "NOT_FOUND"),
        pair("lines[1].termination_reasons", "NOT_ALLOWED"),
        pair("lines[1].assignee.kind", "NOT_ALLOWED"),
        pair("lines[1].due.days", "OUT_OF_RANGE"),
        pair("lines[1].after.line", "NOT_ALLOWED"),
    ];
    expected.sort();
    assert_eq!(found, expected);

    let plan = published(&w, "General", json!({}), &["General clearance"]).await;
    let as_rule: tasks::model::TaskRuleInput = serde_json::from_value(json!({
        "event_code": "EOS_CASE_OPENED", "name_ar": "قاعدة", "name_en": "Synthetic rule",
        "lines": lines(&w, &["Rule task"])
    }))
    .unwrap();
    let error = tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &as_rule)
        .await
        .unwrap_err();
    assert_eq!(details(&error), [pair("event_code", "USE_EXIT_PLANS")]);
    // The rule behind a plan is not listed with the rules, and cannot be changed as a rule.
    let rules = tasks::rules::list(&w.module, &caller(&w.admin), None)
        .await
        .unwrap();
    assert!(
        rules
            .items
            .iter()
            .all(|rule| rule.event_code != "EOS_CASE_OPENED")
    );
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let rule_of_plan: Uuid =
        sqlx::query_scalar("SELECT rule_id FROM exit_plans WHERE tenant_id = $1 AND id = $2")
            .bind(*w.tenant.tenant_id.as_uuid())
            .bind(plan.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    let error = tasks::rules::update(
        &w.module,
        &caller(&w.admin),
        &meta(),
        rule_of_plan,
        &as_rule,
    )
    .await
    .unwrap_err();
    assert_eq!(details(&error), [pair("event_code", "USE_EXIT_PLANS")]);
    w.db.drop_database().await;
}

/// Only `tasks.rule.manage` reads or changes a plan, and another company sees none of it.
#[tokio::test]
async fn only_who_manages_the_rules_reaches_a_plan_and_another_company_sees_none() {
    let w = world().await;
    let plan = published(&w, "General", json!({}), &["General clearance"]).await;
    let content = input(
        "General",
        json!({}),
        lines(&w, &["General clearance"]),
        Some(plan.version),
    );
    let status = ExitPlanStatusInput {
        status: ExitPlanStatus::Draft,
        version: plan.version,
    };
    let default = ExitPlanDefaultInput {
        is_default: true,
        version: plan.version,
    };

    // Every call, as one member: the codes it answered.
    let codes = async |who: &Principal| -> Vec<Option<ErrorCode>> {
        let who = caller(who);
        let m = &w.module;
        let code = |error: AppError| Some(error.code);
        vec![
            tasks::exit_plans::list(m, &who).await.err().and_then(code),
            tasks::exit_plans::get(m, &who, plan.id)
                .await
                .err()
                .and_then(code),
            tasks::exit_plans::matching(m, &who, w.staff_employee)
                .await
                .err()
                .and_then(code),
            tasks::exit_plans::create(m, &who, &meta(), &content)
                .await
                .err()
                .and_then(code),
            tasks::exit_plans::update(m, &who, &meta(), plan.id, &content)
                .await
                .err()
                .and_then(code),
            tasks::exit_plans::duplicate(m, &who, &meta(), plan.id)
                .await
                .err()
                .and_then(code),
            tasks::exit_plans::set_default(m, &who, &meta(), plan.id, &default)
                .await
                .err()
                .and_then(code),
            tasks::exit_plans::set_status(m, &who, &meta(), plan.id, &status)
                .await
                .err()
                .and_then(code),
        ]
    };
    for who in [&w.officer, &w.manager, &w.staff] {
        assert_eq!(codes(who).await, vec![Some(ErrorCode::Forbidden); 8]);
    }
    // Nothing was changed by the refused calls.
    let same = tasks::exit_plans::get(&w.module, &caller(&w.admin), plan.id)
        .await
        .unwrap();
    assert_eq!(same, plan);

    // The HR admin of another company: no plan in his list, and this plan and this employee do not
    // exist for him.
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::HrAdmin,
    )
    .await;
    let listed = tasks::exit_plans::list(&w.module, &caller(&stranger))
        .await
        .unwrap();
    assert_eq!(listed.items, []);
    // His own plan cannot name a role of this company either.
    let answered = codes(&stranger).await;
    assert_eq!(
        answered,
        vec![
            None,
            Some(ErrorCode::NotFound),
            Some(ErrorCode::NotFound),
            Some(ErrorCode::ValidationFailed),
            Some(ErrorCode::NotFound),
            Some(ErrorCode::NotFound),
            Some(ErrorCode::NotFound),
            Some(ErrorCode::NotFound),
        ]
    );
    let same = tasks::exit_plans::get(&w.module, &caller(&w.admin), plan.id)
        .await
        .unwrap();
    assert_eq!(same, plan);
    w.db.drop_database().await;
}
