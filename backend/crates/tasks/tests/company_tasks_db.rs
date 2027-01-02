//! T-0209 against a real PostgreSQL (TestDb): the company's own list of tasks, the tasks of an approval path, what
//! they open once a request is approved on that path, and what a waiting request says about it beforehand. Also: who
//! gets the task of a person who has left, who may change any of it, and that another company sees none of it.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::editor::Editor;
use access::testing::{
    CollectingLog, member, member_with_role, set_membership_status, tenant_with_roles,
};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::config::{RequestTemplate, RequestTypeInput};
use approvals::requests::{RequestReader, RequestStatus};
use approvals::{Approvals, MembershipDirectory};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{DomainEvent, Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, FakeClock, PageRequest, TenantContext};
use serde_json::{Value, json};
use tasks::chain_tasks::{ChainTasks, ChainTasksInput};
use tasks::company_tasks::{CompanyTask, CompanyTaskActiveInput, CompanyTaskInput};
use tasks::model::{
    TaskClosure, TaskListItem, TaskRuleRun, TaskRuleStepNote, TaskRuleStepOutcome, TaskState,
    TaskView,
};
use tasks::runs::RunFilter;
use tasks::tasks::TaskFilter;
use tasks::upcoming::{UpcomingTaskOrigin, UpcomingTasks};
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
/// The company-defined type of the two paths.
const TYPE: &str = "c_synthetic";
/// How many ready tasks a company starts with.
const READY: usize = 9;

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Tasks,
    clock: Arc<FakeClock>,
    owner: Principal,
    admin: Principal,
    officer: Principal,
    staff: Principal,
    staff_employee: Uuid,
    /// Two colleagues who do tasks; `first` is an employee too.
    first: Principal,
    second: Principal,
    request_type: Uuid,
    path_a: Uuid,
    path_b: Uuid,
}

/// The company-defined type [`TYPE`] of `tenant` with two paths.
async fn type_with_paths(db: &TestDb, tenant: &TenantContext) -> (Uuid, [Uuid; 2]) {
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db::testing::owner_tenant_tx(db.migrator(), tenant)
        .await
        .unwrap();
    let request_type: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
         VALUES ($1, $2, 'طلب تجريبي', 'Synthetic request') RETURNING id",
    )
    .bind(t)
    .bind(TYPE)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut paths = [Uuid::nil(); 2];
    for (priority, path) in (0_i32..).zip(paths.iter_mut()) {
        *path = sqlx::query_scalar(
            "INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps) \
             VALUES ($1, $2, 'Path ' || $3::text, $3, \
                     '[{\"actor\": \"ROLE\", \"role_code\": \"hr_admin\", \"sla_days\": 0, \"on_timeout\": \"ESCALATE\"}]') \
             RETURNING id",
        )
        .bind(t)
        .bind(request_type)
        .bind(priority)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    (request_type, paths)
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = |role| member_with_role(db.migrator(), db.app_user(), tenant, role);
    let owner = role(DefaultRole::Owner).await;
    let admin = role(DefaultRole::HrAdmin).await;
    let officer = role(DefaultRole::HrOfficer).await;
    let own = [("employee", DataScope::OwnSelf)];
    let staff = member(db.migrator(), db.app_user(), tenant, &own).await;
    let first = member(db.migrator(), db.app_user(), tenant, &own).await;
    let second = member(db.migrator(), db.app_user(), tenant, &own).await;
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
    let mut employees = Vec::new();
    for (code, who) in [("STAFF", staff), ("FIRST", first)] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, membership_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(who.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        employees.push(id);
    }
    tx.commit().await.unwrap();
    let (request_type, [path_a, path_b]) = type_with_paths(&db, &tenant).await;
    // 2026-12-16 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 16, 9, 0, 0).unwrap(),
    ));
    let module = Tasks::new(db.app_user().clone(), clock.clone(), Arc::new(NoRecords));
    World {
        db,
        tenant,
        module,
        clock,
        owner,
        admin,
        officer,
        staff,
        staff_employee: employees[0],
        first,
        second,
        request_type,
        path_a,
        path_b,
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
fn details(error: &AppError) -> Vec<(&str, &str)> {
    error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect()
}

fn person(who: &Principal) -> Value {
    json!({"kind": "PERSON", "membership_id": who.membership_id})
}

fn input(name: &str, assignee: &Value, version: Option<i32>) -> CompanyTaskInput {
    serde_json::from_value(json!({
        "module": "TRIPS", "name_ar": name, "name_en": format!("{name} EN"), "details": "Synthetic details",
        "due_days": 2, "assignee": assignee, "version": version,
    }))
    .unwrap()
}

async fn add(w: &World, name: &str, assignee: &Value) -> CompanyTask {
    tasks::company_tasks::create(
        &w.module,
        &caller(&w.admin),
        &meta(),
        &input(name, assignee, None),
    )
    .await
    .unwrap()
}

async fn change(w: &World, task: &CompanyTask, assignee: &Value) -> Result<CompanyTask, AppError> {
    tasks::company_tasks::update(
        &w.module,
        &caller(&w.admin),
        &meta(),
        task.id,
        &input(&task.name_ar, assignee, Some(task.version)),
    )
    .await
}

async fn switch(w: &World, task: &CompanyTask, active: bool) -> CompanyTask {
    let input = CompanyTaskActiveInput {
        active,
        version: task.version,
    };
    tasks::company_tasks::set_active(&w.module, &caller(&w.admin), &meta(), task.id, input)
        .await
        .unwrap()
}

async fn all(w: &World) -> Vec<CompanyTask> {
    tasks::company_tasks::list(&w.module, &caller(&w.admin))
        .await
        .unwrap()
        .items
}

async fn set(
    w: &World,
    path: Uuid,
    task_ids: &[Uuid],
    version: i32,
) -> Result<ChainTasks, AppError> {
    let input = ChainTasksInput {
        task_ids: task_ids.to_vec(),
        version,
    };
    tasks::chain_tasks::set(&w.module, &caller(&w.admin), &meta(), path, &input).await
}

fn worker(w: &World) -> Worker {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            tasks::engine::APPLY_JOB,
            tasks::engine::ApplyHandler::new(w.clock.clone()),
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_CANCELLED,
        tasks::engine::RECORD_STATE_CHANGED,
        tasks::engine::TASK_CLOSED,
    ] {
        registry
            .subscribe(event, tasks::engine::APPLY_JOB, Retry::UpTo(3))
            .unwrap();
    }
    Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("company-tasks-test"),
    )
    .unwrap()
}

/// Publishes `event` and runs the engine until the queue is empty.
async fn happened(w: &World, event: DomainEvent) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    jobs::publish(&mut tx, event).await.unwrap();
    tx.commit().await.unwrap();
    let worker = worker(w);
    for _ in 0..40 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// A request of [`TYPE`] sent by the staff member on `path`, decided; its event has not happened yet.
async fn request(w: &World, path: Uuid) -> Uuid {
    request_with(w, path, json!({})).await
}

/// [`request`] with facts.
async fn request_with(w: &World, path: Uuid, facts: Value) -> Uuid {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
           chain_id, chain_version, steps, status, decided_at, facts) \
         VALUES ($1, $2, $3, $4, $5, 1, '[]', 'APPROVED', now(), $6) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.request_type)
    .bind(w.staff.membership_id)
    .bind(w.staff_employee)
    .bind(path)
    .bind(facts)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// A request that waits for a decision on `path`.
async fn waiting_on(w: &World, path: Uuid) -> Uuid {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
           chain_id, chain_version, steps, status, current_step, assignee_membership_id) \
         VALUES ($1, $2, $3, $4, $5, 1, '[]', 'IN_APPROVAL', 1, $6) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.request_type)
    .bind(w.staff.membership_id)
    .bind(w.staff_employee)
    .bind(path)
    .bind(w.owner.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// A request of [`waiting_on`] is approved.
async fn decided(w: &World, request: Uuid) {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE approval_requests SET status = 'APPROVED', decided_at = now(), current_step = NULL, \
           assignee_membership_id = NULL WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(request)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn approve(w: &World, request: Uuid) {
    let payload = json!({"request_id": request, "module": null, "entity_ref": null});
    happened(w, DomainEvent::new(approvals::REQUEST_APPROVED, payload)).await;
}

/// A request approved on `path`.
async fn approved(w: &World, path: Uuid) -> Uuid {
    let id = request(w, path).await;
    approve(w, id).await;
    id
}

/// A reader from whom nothing of a waiting request is withheld.
const PARTY: RequestReader = RequestReader {
    status: RequestStatus::InApproval,
    sees_answers: true,
    facts_hidden: false,
};

/// What the request says to who manages the rules.
async fn forecast(w: &World, request: Uuid) -> UpcomingTasks {
    told(w, &w.owner, request, PARTY).await
}

async fn told(w: &World, who: &Principal, request: Uuid, reader: RequestReader) -> UpcomingTasks {
    tasks::upcoming::of_request(&w.module, &caller(who), request, reader)
        .await
        .unwrap()
}

async fn mine(w: &World, who: &Principal) -> Vec<TaskListItem> {
    let filter = TaskFilter {
        view: Some(TaskView::Mine),
        include_closed: true,
        ..TaskFilter::default()
    };
    let page = PageRequest::new(Some(200), None).unwrap();
    tasks::tasks::list(&w.module, &caller(who), filter, &page)
        .await
        .unwrap()
        .items
}

async fn titles(w: &World, who: &Principal) -> Vec<String> {
    let mut titles: Vec<String> = mine(w, who).await.into_iter().map(|t| t.title).collect();
    titles.sort_unstable();
    titles
}

async fn log(w: &World, request: Uuid) -> Vec<TaskRuleRun> {
    let filter = RunFilter {
        rule_id: None,
        source_ref: Some(request),
    };
    let page = PageRequest::new(None, None).unwrap();
    tasks::runs::list(&w.module, &caller(&w.owner), filter, &page)
        .await
        .unwrap()
        .items
}

// --- the list -----------------------------------------------------------------------------------

#[tokio::test]
async fn a_company_adds_changes_switches_off_and_removes_its_tasks() {
    let w = world().await;
    // The examples come once; a removed one does not come back and a changed one stays changed.
    let ready = all(&w).await;
    assert_eq!(ready.len(), READY);
    assert!(ready.iter().all(|t| {
        t.ready_made
            && t.active
            && !t.assignee.missing
            && t.assignee
                .role
                .as_ref()
                .is_some_and(|role| role.code == "hr_admin")
    }));
    let admin = caller(&w.admin);
    tasks::company_tasks::remove(&w.module, &admin, &meta(), ready[0].id, ready[0].version)
        .await
        .unwrap();
    let edited = change(&w, &ready[1], &person(&w.first)).await.unwrap();
    assert_eq!(edited.version, ready[1].version + 1);
    let after = all(&w).await;
    assert_eq!(after.len(), READY - 1);
    assert!(after.iter().all(|t| t.id != ready[0].id));
    let again = after.iter().find(|t| t.id == ready[1].id).unwrap();
    assert_eq!(again, &edited);
    let doer = again.assignee.person.as_ref().unwrap();
    assert_eq!(doer.membership_id, w.first.membership_id);

    let task = add(&w, "مهمة الرحلة", &person(&w.second)).await;
    assert!(!task.ready_made && task.active && task.used_by.is_empty());
    assert_eq!((task.due_days, task.version), (2, 1));
    let off = switch(&w, &task, false).await;
    assert!(!off.active);

    // Somebody who still sees the first version changes nothing.
    let stale = change(&w, &task, &person(&w.first)).await.unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    assert_eq!(details(&stale), [("version", "STATE_CHANGED")]);
    let stale = tasks::company_tasks::remove(&w.module, &admin, &meta(), task.id, task.version)
        .await
        .unwrap_err();
    assert_eq!(details(&stale), [("version", "STATE_CHANGED")]);

    // On a path it is not removed; taken off the path it is.
    let given = set(&w, w.path_a, &[task.id], 0).await.unwrap();
    assert_eq!(given.tasks[0].used_by[0].chain_id, w.path_a);
    let used = tasks::company_tasks::remove(&w.module, &admin, &meta(), task.id, off.version)
        .await
        .unwrap_err();
    assert_eq!(used.code, ErrorCode::Conflict);
    assert_eq!(details(&used), [("task", "IN_USE")]);
    set(&w, w.path_a, &[], given.version).await.unwrap();
    tasks::company_tasks::remove(&w.module, &admin, &meta(), task.id, off.version)
        .await
        .unwrap();
    let gone = change(&w, &off, &person(&w.first)).await.unwrap_err();
    assert_eq!(gone.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_task_that_cannot_work_is_refused_with_the_place_of_the_mistake() {
    let w = world().await;
    let bad = async |change: Value| {
        let mut body = json!({"module": "GENERAL", "name_ar": "مهمة عامة", "name_en": "General task",
                              "assignee": person(&w.first)});
        body.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        let input: CompanyTaskInput = serde_json::from_value(body).unwrap();
        let error = tasks::company_tasks::create(&w.module, &caller(&w.admin), &meta(), &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        details(&error)
            .into_iter()
            .map(|(field, code)| format!("{field} {code}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        bad(json!({"due_days": 366})).await,
        ["due_days OUT_OF_RANGE"]
    );
    assert_eq!(
        bad(json!({"name_en": "Call {salary}"})).await,
        ["name_en UNKNOWN_PLACEHOLDER"]
    );
    // One person or one role, and it is named.
    assert_eq!(
        bad(json!({"assignee": {"kind": "SUBJECT_MANAGER"}})).await,
        ["assignee.kind NOT_ALLOWED"]
    );
    assert_eq!(
        bad(json!({"assignee": {"kind": "PERSON"}})).await,
        ["assignee.membership_id REQUIRED"]
    );
    assert_eq!(
        bad(json!({"assignee": {"kind": "ROLE", "role_id": Uuid::now_v7()}})).await,
        ["assignee.role_id NOT_FOUND"]
    );
    leaves(&w, &w.first, "2026-12-15").await;
    assert_eq!(bad(json!({})).await, ["assignee.membership_id HAS_LEFT"]);

    // The tasks of a path: known, once each.
    let task = add(&w, "مهمة", &person(&w.second)).await.id;
    let unknown = set(&w, w.path_a, &[task, task, Uuid::now_v7()], 0)
        .await
        .unwrap_err();
    assert_eq!(
        details(&unknown),
        [("task_ids[1]", "DUPLICATE"), ("task_ids[2]", "NOT_FOUND")]
    );
    let many: Vec<Uuid> = (0..21).map(|_| Uuid::now_v7()).collect();
    let many = set(&w, w.path_a, &many, 0).await.unwrap_err();
    assert_eq!(details(&many), [("task_ids", "TOO_MANY")]);
    w.db.drop_database().await;
}

// --- what a path opens --------------------------------------------------------------------------

#[tokio::test]
async fn one_change_of_the_assignee_counts_on_every_path_from_then_on() {
    let w = world().await;
    let task = add(&w, "مهمة مشتركة", &person(&w.first)).await;
    let only_a = add(&w, "مهمة المسار الأول", &person(&w.second)).await;
    let a = set(&w, w.path_a, &[task.id, only_a.id], 0).await.unwrap();
    assert_eq!(a.version, 1);
    set(&w, w.path_b, &[task.id], 0).await.unwrap();
    let listed = tasks::chain_tasks::list(&w.module, &caller(&w.admin), w.request_type)
        .await
        .unwrap()
        .items;
    let of = |path| listed.iter().find(|item| item.chain_id == path).unwrap();
    assert_eq!((of(w.path_a).tasks.len(), of(w.path_b).tasks.len()), (2, 1));
    assert_eq!(of(w.path_b).tasks[0].used_by.len(), 2);

    // Each path opens its own tasks, once however often the event is told.
    let on_a = approved(&w, w.path_a).await;
    approve(&w, on_a).await;
    assert_eq!(titles(&w, &w.first).await, ["مهمة مشتركة"]);
    assert_eq!(titles(&w, &w.second).await, ["مهمة المسار الأول"]);
    approved(&w, w.path_b).await;
    assert_eq!(titles(&w, &w.first).await.len(), 2);
    assert_eq!(titles(&w, &w.second).await.len(), 1);
    let opened = mine(&w, &w.first).await.remove(0).id;
    let opened = tasks::tasks::get(&w.module, &caller(&w.first), opened)
        .await
        .unwrap();
    assert_eq!(opened.details.as_deref(), Some("Synthetic details"));

    // The new assignee gets what opens from now on, on both paths; the open tasks stay where they are.
    let task = change(&w, &task, &person(&w.second)).await.unwrap();
    approved(&w, w.path_a).await;
    approved(&w, w.path_b).await;
    assert_eq!(titles(&w, &w.first).await.len(), 2);
    assert_eq!(titles(&w, &w.second).await.len(), 4);

    // Off: it stays on its paths and opens nothing. A path with nothing that is on logs no run.
    switch(&w, &task, false).await;
    approved(&w, w.path_a).await;
    let quiet = approved(&w, w.path_b).await;
    assert_eq!(titles(&w, &w.second).await.len(), 5);
    assert!(log(&w, quiet).await.is_empty());

    // Two people give a path its tasks: the second one is told.
    let late = set(&w, w.path_a, &[], 0).await.unwrap_err();
    assert_eq!(details(&late), [("version", "STATE_CHANGED")]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_tasks_of_the_type_keep_working_beside_those_of_the_path() {
    let w = world().await;
    let rule: tasks::model::TaskRuleInput = serde_json::from_value(json!({
        "event_code": "REQUEST_APPROVED", "name_ar": "بعد الموافقة", "name_en": "After approval",
        "condition": {"request_type_codes": [TYPE]},
        "lines": [{"title": "Task of the type", "assignee": person(&w.first),
                   "due": {"kind": "AFTER_EVENT", "days": 1}},
                  {"title": "Then this", "assignee": {"kind": "LAST_APPROVER"}, "after": {"line": 0},
                   "due": {"kind": "AFTER_EVENT", "days": 4}}],
    }))
    .unwrap();
    tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &rule)
        .await
        .unwrap();
    let rules = async || {
        tasks::rules::list(&w.module, &caller(&w.admin), None)
            .await
            .unwrap()
            .items
            .into_iter()
            .map(|rule| rule.id)
            .collect::<Vec<_>>()
    };
    let before = rules().await;
    let task = add(&w, "مهمة المسار", &person(&w.second)).await;
    set(&w, w.path_a, &[task.id], 0).await.unwrap();
    // The rule of a path is not one of the company's rules, and is not changed like one.
    assert_eq!(rules().await, before);

    // What the request says beforehand is what opens.
    let id = request(&w, w.path_a).await;
    let says = forecast(&w, id).await;
    assert!(says.waiting);
    let said: Vec<_> = says
        .items
        .iter()
        .map(|item| {
            (
                item.title_ar.as_str(),
                item.origin,
                item.doer.person.as_ref().map(|who| who.membership_id),
                item.due_days,
                item.after_another,
            )
        })
        .collect();
    let (first, second) = (w.first.membership_id, w.second.membership_id);
    assert_eq!(
        said,
        [
            (
                "Task of the type",
                UpcomingTaskOrigin::Type,
                Some(first),
                1,
                false
            ),
            ("Then this", UpcomingTaskOrigin::Type, None, 4, true),
            (
                "مهمة المسار",
                UpcomingTaskOrigin::Chain,
                Some(second),
                2,
                false
            ),
        ]
    );
    assert_eq!(says.items[2].title_en, "مهمة المسار EN");
    assert!(
        says.items
            .iter()
            .all(|item| !item.doer.missing && !item.conditional)
    );
    approve(&w, id).await;
    assert_eq!(titles(&w, &w.first).await, ["Task of the type"]);
    assert_eq!(titles(&w, &w.second).await, ["مهمة المسار"]);
    let runs = log(&w, id).await;
    assert_eq!(runs.len(), 2);
    let of_path = runs
        .iter()
        .find(|run| !before.contains(&run.rule.id))
        .unwrap();
    let edit = tasks::rules::update(
        &w.module,
        &caller(&w.admin),
        &meta(),
        of_path.rule.id,
        &rule,
    )
    .await;
    assert_eq!(edit.unwrap_err().code, ErrorCode::NotFound);

    // The other path has the tasks of the type only.
    let other = request(&w, w.path_b).await;
    assert_eq!(forecast(&w, other).await.items.len(), 2);

    // The request is withdrawn: its open tasks are closed.
    let payload = json!({"request_id": id, "request_type_code": TYPE, "module": null, "entity_ref": null, "round": 1});
    happened(&w, DomainEvent::new(approvals::REQUEST_CANCELLED, payload)).await;
    let closed = mine(&w, &w.second).await.remove(0);
    assert_eq!(closed.state, TaskState::Cancelled);
    assert_eq!(closed.closed_as, Some(TaskClosure::SourceCancelled));
    w.db.drop_database().await;
}

// --- a person who has left ----------------------------------------------------------------------

/// Ends the employment of `who`; `last` is his last working day.
async fn leaves(w: &World, who: &Principal, last: &str) {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = $3::text::date \
         WHERE tenant_id = $1 AND membership_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .bind(last)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn the_task_of_a_person_who_has_left_goes_to_hr_and_then_to_the_owner() {
    let w = world().await;
    let his = add(&w, "مهمة الأول", &person(&w.first)).await;
    let hers = add(&w, "مهمة الثانية", &person(&w.second)).await;
    set(&w, w.path_a, &[his.id], 0).await.unwrap();
    set(&w, w.path_b, &[hers.id], 0).await.unwrap();
    let doer = async |id: Uuid| {
        let task = all(&w).await.into_iter().find(|t| t.id == id).unwrap();
        (
            task.assignee.missing,
            task.assignee.stand_in.map(|role| role.code),
        )
    };

    // On his last working day the task is still his.
    leaves(&w, &w.first, "2026-12-16").await;
    assert_eq!(doer(his.id).await, (false, None));
    approved(&w, w.path_a).await;
    assert_eq!(titles(&w, &w.first).await, ["مهمة الأول"]);

    // After it the HR admins get it, the page and the request say so, and the log too.
    leaves(&w, &w.first, "2026-12-15").await;
    assert_eq!(doer(his.id).await, (true, Some("hr_admin".into())));
    let id = request(&w, w.path_a).await;
    let says = forecast(&w, id).await.items.remove(0).doer;
    assert!(says.missing && says.stand_in.is_some_and(|role| role.code == "hr_admin"));
    approve(&w, id).await;
    assert_eq!(titles(&w, &w.first).await.len(), 1);
    assert_eq!(titles(&w, &w.admin).await, ["مهمة الأول"]);
    let note = log(&w, id).await[0].steps[0].note;
    assert_eq!(note, Some(TaskRuleStepNote::AssigneeFallback));
    // Anything else of the task may still be changed; he stays named until another is.
    let kept = change(&w, &his, &person(&w.first)).await.unwrap();
    assert!(kept.assignee.missing);

    // A closed account is the same; with no HR admin left the owner gets the task.
    set_membership_status(w.db.app_user(), &w.second, "suspended").await;
    set_membership_status(w.db.app_user(), &w.admin, "suspended").await;
    let id = request(&w, w.path_b).await;
    let says = forecast(&w, id).await.items.remove(0).doer;
    assert!(says.missing && says.stand_in.is_some_and(|role| role.code == "owner"));
    approve(&w, id).await;
    assert_eq!(titles(&w, &w.owner).await, ["مهمة الثانية"]);
    w.db.drop_database().await;
}

// --- who may, and other companies ---------------------------------------------------------------

/// Every operation of `who` on `task`, on `path` and on the type of `w`: the code of each refusal.
async fn attempts(
    w: &World,
    who: &Principal,
    task: &CompanyTask,
    path: Uuid,
) -> Vec<Option<ErrorCode>> {
    let who = &caller(who);
    let code = |error: AppError| error.code;
    let body = input("مهمة", &person(&w.first), Some(task.version));
    let active = CompanyTaskActiveInput {
        active: false,
        version: task.version,
    };
    let tasks_of_path = ChainTasksInput {
        task_ids: vec![],
        version: 1,
    };
    let (m, meta) = (&w.module, &meta());
    vec![
        tasks::company_tasks::update(m, who, meta, task.id, &body)
            .await
            .err()
            .map(code),
        tasks::company_tasks::set_active(m, who, meta, task.id, active)
            .await
            .err()
            .map(code),
        tasks::company_tasks::remove(m, who, meta, task.id, task.version)
            .await
            .err()
            .map(code),
        tasks::chain_tasks::list(m, who, w.request_type)
            .await
            .err()
            .map(code),
        tasks::chain_tasks::set(m, who, meta, path, &tasks_of_path)
            .await
            .err()
            .map(code),
    ]
}

#[tokio::test]
async fn only_who_manages_rules_may_and_another_company_sees_none_of_it() {
    let w = world().await;
    let task = add(&w, "مهمة الشركة الأولى", &person(&w.first)).await;
    set(&w, w.path_a, &[task.id], 0).await.unwrap();

    for who in [&w.officer, &w.staff] {
        let refused = attempts(&w, who, &task, w.path_a).await;
        assert_eq!(refused, vec![Some(ErrorCode::Forbidden); 5]);
        let list = tasks::company_tasks::list(&w.module, &caller(who)).await;
        assert_eq!(list.unwrap_err().code, ErrorCode::Forbidden);
        let body = input("مهمة", &person(&w.first), None);
        let add = tasks::company_tasks::create(&w.module, &caller(who), &meta(), &body).await;
        assert_eq!(add.unwrap_err().code, ErrorCode::Forbidden);
    }

    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let foreign = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let (_, [their_path, _]) = type_with_paths(&w.db, &other).await;
    let hidden = attempts(&w, &foreign, &task, w.path_a).await;
    assert_eq!(hidden, vec![Some(ErrorCode::NotFound); 5]);
    let list = tasks::company_tasks::list(&w.module, &caller(&foreign))
        .await
        .unwrap()
        .items;
    assert_eq!(list.len(), READY);
    assert!(list.iter().all(|t| t.id != task.id));
    // Neither our task on their path nor our person on their task, in the words of an unknown one.
    let input_of_path = ChainTasksInput {
        task_ids: vec![task.id],
        version: 0,
    };
    let refused = tasks::chain_tasks::set(
        &w.module,
        &caller(&foreign),
        &meta(),
        their_path,
        &input_of_path,
    )
    .await
    .unwrap_err();
    assert_eq!(details(&refused), [("task_ids[0]", "NOT_FOUND")]);
    let body = input("مهمة", &person(&w.first), None);
    let refused = tasks::company_tasks::create(&w.module, &caller(&foreign), &meta(), &body)
        .await
        .unwrap_err();
    assert_eq!(details(&refused), [("assignee.membership_id", "NOT_FOUND")]);
    let id = request(&w, w.path_a).await;
    let hidden = tasks::upcoming::of_request(&w.module, &caller(&foreign), id, PARTY).await;
    assert_eq!(hidden.unwrap_err().code, ErrorCode::NotFound);

    // Nothing of ours changed.
    let ours = all(&w).await.into_iter().find(|t| t.id == task.id).unwrap();
    assert_eq!((ours.version, ours.used_by.len()), (task.version, 1));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_task_nobody_is_named_for_yet_opens_for_hr_until_somebody_is() {
    let w = world().await;
    let task = add(&w, "مهمة بلا مسؤول", &Value::Null).await;
    assert!(task.assignee.person.is_none() && task.assignee.role.is_none());
    assert!(task.assignee.missing);
    assert_eq!(task.assignee.stand_in.as_ref().unwrap().code, "hr_admin");
    set(&w, w.path_a, &[task.id], 0).await.unwrap();
    let id = request(&w, w.path_a).await;
    let says = forecast(&w, id).await.items.remove(0).doer;
    assert_eq!(says, task.assignee);
    approve(&w, id).await;
    assert_eq!(titles(&w, &w.admin).await, ["مهمة بلا مسؤول"]);

    // Named later: he gets what opens from then on. He can be taken off again.
    let named = change(&w, &task, &person(&w.first)).await.unwrap();
    assert!(!named.assignee.missing);
    approved(&w, w.path_a).await;
    assert_eq!(titles(&w, &w.first).await.len(), 1);
    assert_eq!(titles(&w, &w.admin).await.len(), 1);
    let cleared = change(&w, &named, &Value::Null).await.unwrap();
    assert!(cleared.assignee.missing && cleared.assignee.person.is_none());

    // An edit that says nothing about the assignee is refused, and so is a person who is not named.
    let silent = json!({"module": "TRIPS", "name_ar": "مهمة", "name_en": "Task"});
    assert!(serde_json::from_value::<CompanyTaskInput>(silent).is_err());
    let unnamed = change(&w, &cleared, &json!({"kind": "PERSON"}))
        .await
        .unwrap_err();
    assert_eq!(details(&unnamed), [("assignee.membership_id", "REQUIRED")]);
    w.db.drop_database().await;
}

/// T-0236: a copied path opens the same tasks. A removed one opens them for a request that waited on it, and holds a
/// task back only so long.
#[tokio::test]
async fn a_copied_path_brings_its_tasks_and_a_removed_one_keeps_them_for_who_waits() {
    use approvals::config::{ChainCopyInput, copy_chain, remove_chain};

    let w = world().await;
    let engine = Approvals::new(
        w.db.app_user().clone(),
        Arc::new(MembershipDirectory),
        w.clock.clone(),
    )
    .with_chain_part(Arc::new(tasks::chain_tasks::PathTasks));
    let admin = caller(&w.admin);
    let one = add(&w, "مهمة أولى", &person(&w.first)).await;
    let two = add(&w, "مهمة ثانية", &person(&w.first)).await;
    set(&w, w.path_a, &[two.id, one.id], 0).await.unwrap();
    let name = ChainCopyInput {
        name: "Copy".into(),
    };
    let copy = copy_chain(&engine, &admin, &meta(), w.path_a, &name)
        .await
        .unwrap();
    let tasks_of = async |chain: Uuid| {
        tasks::chain_tasks::list(&w.module, &admin, w.request_type)
            .await
            .unwrap()
            .items
            .into_iter()
            .find(|path| path.chain_id == chain)
            .map(|path| path.tasks.iter().map(|task| task.id).collect::<Vec<_>>())
    };
    assert_eq!(tasks_of(copy.id).await, Some(vec![two.id, one.id]));

    let waiting = waiting_on(&w, w.path_a).await;
    remove_chain(&engine, &admin, &meta(), copy.id, None)
        .await
        .unwrap();
    remove_chain(&engine, &admin, &meta(), w.path_a, None)
        .await
        .unwrap();
    assert_eq!(tasks_of(w.path_a).await, None);
    let refused = set(&w, w.path_a, &[one.id], 1).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    assert_eq!(forecast(&w, waiting).await.items.len(), 2);
    let refused = tasks::company_tasks::remove(&w.module, &admin, &meta(), one.id, one.version)
        .await
        .unwrap_err();
    assert_eq!(details(&refused), [("task", "WAITING_REQUESTS")]);

    decided(&w, waiting).await;
    approve(&w, waiting).await;
    let mut opened = titles(&w, &w.first).await;
    opened.sort_unstable();
    assert_eq!(opened, ["مهمة أولى", "مهمة ثانية"]);
    tasks::company_tasks::remove(&w.module, &admin, &meta(), one.id, one.version)
        .await
        .unwrap();
    w.db.drop_database().await;
}

/// q0179-1.
#[tokio::test]
async fn a_role_is_kept_by_the_task_it_does_and_freed_when_the_task_is_removed() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system) \
         VALUES ($1, 'c_synthetic', 'دور تجريبي', 'Synthetic role', false) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let task = add(&w, "مهمة الدور", &json!({"kind": "ROLE", "role_id": role})).await;
    // Nobody holds it: the task waits for the role itself.
    assert!(task.assignee.missing && task.assignee.stand_in.is_none());

    let owner = caller(&w.owner);
    let log = CollectingLog::default();
    let delete = async || {
        let editor = Editor {
            database: w.db.app_user(),
            caller: &owner,
            log: &log,
            registry: &REGISTRY,
        };
        access::editor::delete_role(editor, "c_synthetic").await
    };
    let refused = delete().await.unwrap_err();
    assert_eq!(details(&refused), [("role_code", "ROLE_NAMED")]);
    let told = tasks::company_tasks::role_not_deleted(&w.module, &w.tenant, "c_synthetic", refused)
        .await
        .unwrap();
    assert_eq!(told.code, ErrorCode::Conflict);
    assert_eq!(details(&told), [("role_code", "ROLE_ON_TASK")]);
    assert!(told.message.contains("مهمة الدور"));

    tasks::company_tasks::remove(&w.module, &caller(&w.admin), &meta(), task.id, task.version)
        .await
        .unwrap();
    delete().await.unwrap();
    w.db.drop_database().await;
}

/// T-0299: of a violation report nobody is given a task who is the person it is about, by name or by a role he holds. The log
/// says so, to everybody but him.
#[tokio::test]
async fn no_task_about_a_request_goes_to_who_must_not_know_of_it() {
    let w = world().await;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    // The only HR admin is the person it is about.
    sqlx::query("UPDATE employees SET membership_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.staff_employee)
        .bind(w.admin.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE approval_request_types SET code = 'violation_report' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.request_type)
    .execute(&mut *tx)
    .await
    .unwrap();
    let role: Uuid =
        sqlx::query_scalar("SELECT id FROM roles WHERE tenant_id = $1 AND code = 'hr_admin'")
            .bind(w.tenant.tenant_id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    let himself = add(&w, "مهمة له", &person(&w.admin)).await;
    let other = add(&w, "مهمة لغيره", &person(&w.second)).await;
    let pool = add(&w, "مهمة دوره", &json!({"kind": "ROLE", "role_id": role})).await;
    set(&w, w.path_a, &[himself.id, other.id, pool.id], 0)
        .await
        .unwrap();

    let waiting = waiting_on(&w, w.path_a).await;
    let coming: Vec<String> = forecast(&w, waiting)
        .await
        .items
        .into_iter()
        .map(|one| one.title_ar)
        .collect();
    assert_eq!(coming, ["مهمة لغيره"]);

    let request = approved(&w, w.path_a).await;
    assert!(mine(&w, &w.admin).await.is_empty());
    assert_eq!(titles(&w, &w.second).await, ["مهمة لغيره"]);
    let runs = log(&w, request).await;
    assert_eq!(runs.len(), 1);
    let outcomes: Vec<_> = runs[0].steps.iter().map(|step| step.outcome).collect();
    assert_eq!(
        outcomes,
        [
            TaskRuleStepOutcome::SubjectNotTold,
            TaskRuleStepOutcome::Opened,
            TaskRuleStepOutcome::SubjectNotTold,
        ]
    );
    // He manages the rules, and his log does not show that there is such a request.
    let page = PageRequest::new(None, None).unwrap();
    let his = tasks::runs::list(&w.module, &caller(&w.admin), RunFilter::default(), &page)
        .await
        .unwrap();
    assert!(his.items.is_empty());
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.admin.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(told, 0);
    w.db.drop_database().await;
}

/// q1168-1 to q1168-3.
#[tokio::test]
async fn a_reader_is_told_no_more_of_the_coming_tasks_than_of_the_request() {
    let w = world().await;
    let rule = async |name: &str, min_amount: Option<i64>, condition: Value| {
        let rule: tasks::model::TaskRuleInput = serde_json::from_value(json!({
            "event_code": "REQUEST_APPROVED", "name_ar": "بعد الموافقة", "name_en": "After approval",
            "condition": {"request_type_codes": [TYPE], "min_amount": min_amount},
            "lines": [{"title": name, "assignee": person(&w.second), "condition": condition,
                       "due": {"kind": "AFTER_EVENT", "days": 1}}],
        }))
        .unwrap();
        tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &rule)
            .await
            .unwrap();
    };
    rule("Big amount", Some(1_000_000), Value::Null).await;
    let long = json!({"field": "request.days", "op": "gte", "value": 10});
    rule("Many days", None, long).await;
    let task = add(&w, "مهمة المسار", &person(&w.first)).await;
    set(&w, w.path_a, &[task.id], 0).await.unwrap();
    let above = json!({"amount": 2_000_000, "days": 12});
    let below = json!({"amount": 500_000, "days": 3});
    let above = request_with(&w, w.path_a, above).await;
    let below = request_with(&w, w.path_a, below).await;

    let whole = told(&w, &w.staff, above, PARTY).await;
    assert!(whole.waiting && !whole.withheld);
    assert_eq!(whole.items.len(), 3);
    assert_eq!(told(&w, &w.staff, below, PARTY).await.items.len(), 1);

    // A fact is hidden from him: both requests look the same, so neither tells about a limit.
    let hidden = RequestReader {
        facts_hidden: true,
        ..PARTY
    };
    let seen = told(&w, &w.officer, above, hidden).await;
    assert!(seen.withheld);
    assert_eq!(seen.items.len(), 1);
    assert_eq!(seen.items[0].title_ar, "مهمة المسار");
    assert_eq!(told(&w, &w.officer, below, hidden).await, seen);

    // The person a request is about, sent by somebody else, reads none of it.
    let about_him = RequestReader {
        sees_answers: false,
        ..PARTY
    };
    let none = told(&w, &w.staff, above, about_him).await;
    assert!(none.waiting && none.withheld && none.items.is_empty());
    let decided = RequestReader {
        status: RequestStatus::Approved,
        ..PARTY
    };
    let none = told(&w, &w.staff, above, decided).await;
    assert!(!none.waiting && !none.withheld && none.items.is_empty());

    // The colleague has left: only who manages the rules is told so, the others which role gets the task.
    leaves(&w, &w.first, "2026-12-15").await;
    let doer = async |who: &Principal| told(&w, who, below, PARTY).await.items.remove(0).doer;
    let to_staff = doer(&w.staff).await;
    assert!(to_staff.person.is_none());
    assert_eq!(to_staff.stand_in.as_ref().unwrap().code, "hr_admin");
    let to_admin = doer(&w.admin).await;
    assert_eq!(
        to_admin.person.as_ref().unwrap().membership_id,
        w.first.membership_id
    );
    // To him it looks the same as a task nobody is named for yet.
    let cleared = change(&w, &task, &Value::Null).await.unwrap();
    assert!(cleared.assignee.person.is_none());
    assert_eq!(doer(&w.staff).await, to_staff);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_draft_type_is_deleted_with_the_tasks_of_its_paths() {
    let w = world().await;
    let engine = Approvals::new(
        w.db.app_user().clone(),
        Arc::new(MembershipDirectory),
        w.clock.clone(),
    );
    let admin = caller(&w.admin);
    let draft = approvals::config::create_type(
        &engine,
        &admin,
        &meta(),
        &RequestTypeInput {
            name_ar: "مسودة".into(),
            name_en: "Draft".into(),
            template: Some(RequestTemplate::GeneralHr),
            ..RequestTypeInput::default()
        },
    )
    .await
    .unwrap();
    let path = tasks::chain_tasks::list(&w.module, &admin, draft.id)
        .await
        .unwrap()
        .items
        .remove(0);
    assert!(path.tasks.is_empty() && path.version == 0);
    let task = add(&w, "مهمة المسودة", &person(&w.first)).await;
    set(&w, path.chain_id, &[task.id], 0).await.unwrap();
    approvals::config::delete_type(&engine, &admin, &meta(), draft.id)
        .await
        .unwrap();
    // The task stays in the list, free to be removed.
    tasks::company_tasks::remove(&w.module, &admin, &meta(), task.id, task.version)
        .await
        .unwrap();
    w.db.drop_database().await;
}
