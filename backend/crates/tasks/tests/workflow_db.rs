//! T-0199 slice 1 against a real PostgreSQL (TestDb): an approved request opens the tasks configured
//! on its type, a task gives a result back, and the result decides which task opens next and for
//! whom. Also: the plan of a run is frozen, every line is decided once, a receiver sees the result
//! and nothing more, the log shows no answers, and another company sees none of it. Synthetic data
//! only.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// One test writes a whole task as one `json!` value.
#![recursion_limit = "256"]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{DomainEvent, Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, FakeClock, PageRequest, TenantContext};
use serde_json::{Value, json};
use tasks::model::{
    TaskActionInput, TaskChecklistTickInput, TaskDoneInput, TaskListItem, TaskRule,
    TaskRuleMismatch, TaskRuleRun, TaskRuleRunOutcome, TaskRuleStepNote, TaskRuleStepOutcome,
    TaskState, TaskView,
};
use tasks::runs::RunFilter;
use tasks::tasks::TaskFilter;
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

/// The free text of an answer: it may be read on the task and nowhere else.
const SECRET: &str = "synthetic-answer-text";

struct World {
    db: TestDb,
    tenant: TenantContext,
    clock: Arc<FakeClock>,
    module: Tasks,
    admin: Principal,
    officer: Principal,
    manager: Principal,
    staff: Principal,
    other: Principal,
    staff_employee: Uuid,
    manager_employee: Uuid,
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
    employee("OTHER", other.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(manager_employee)
        .bind(staff_employee)
        .execute(&mut *tx)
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
        other,
        staff_employee,
        manager_employee,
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

/// A worker process of the engine that claims `batch` jobs at a time.
fn worker(w: &World, id: &str, batch: u8) -> Worker {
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
    let config = WorkerConfig {
        batch_size: batch,
        ..WorkerConfig::new(id)
    };
    Worker::new(w.db.app_worker().clone(), registry, config).unwrap()
}

/// Runs the engine until the queue is empty.
async fn drain(w: &World) {
    let worker = worker(w, "workflow-test", 10);
    for _ in 0..40 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

async fn publish(w: &World, event: DomainEvent) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    jobs::publish(&mut tx, event).await.unwrap();
    tx.commit().await.unwrap();
}

/// A decided request of type `code` about `subject`, sent by the staff member.
async fn request(
    w: &World,
    code: &str,
    module: Option<&str>,
    status: &str,
    subject: Uuid,
    facts: Value,
) -> Uuid {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let known: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM approval_request_types WHERE tenant_id = $1 AND code = $2",
    )
    .bind(t)
    .bind(code)
    .fetch_optional(&mut *tx)
    .await
    .unwrap();
    let request_type = match known {
        Some(id) => id,
        None => sqlx::query_scalar(
            "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en, module) \
             VALUES ($1, $2, $2, $2, $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(module)
        .fetch_one(&mut *tx)
        .await
        .unwrap(),
    };
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
           chain_id, chain_version, steps, status, decided_at, entity_ref, facts) \
         VALUES ($1, $2, $3, $4, gen_random_uuid(), 1, '[]', $5, now(), gen_random_uuid(), $6) RETURNING id",
    )
    .bind(t)
    .bind(request_type)
    .bind(w.staff.membership_id)
    .bind(subject)
    .bind(status)
    .bind(facts)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn approve(w: &World, request: Uuid, module: Option<&str>) {
    publish(
        w,
        DomainEvent::new(
            approvals::REQUEST_APPROVED,
            json!({"request_id": request, "module": module, "entity_ref": Uuid::now_v7()}),
        ),
    )
    .await;
    drain(w).await;
}

/// An approved leave request of `days` days, its event handled.
async fn leave(w: &World, days: i64) -> Uuid {
    let id = request(
        w,
        "leave",
        Some("leave"),
        "APPROVED",
        w.staff_employee,
        json!({"leave_type_code": "annual", "days": days}),
    )
    .await;
    approve(w, id, Some("leave")).await;
    id
}

/// A rule input for approved requests of `types`.
fn rule_input(types: &[&str], lines: Value) -> tasks::model::TaskRuleInput {
    serde_json::from_value(json!({
        "event_code": "REQUEST_APPROVED", "name_ar": "بعد الموافقة", "name_en": "After approval",
        "condition": {"request_type_codes": types}, "lines": lines,
    }))
    .unwrap()
}

async fn rule(w: &World, types: &[&str], lines: Value) -> Result<TaskRule, AppError> {
    tasks::rules::create(
        &w.module,
        &caller(&w.admin),
        &meta(),
        &rule_input(types, lines),
    )
    .await
}

/// Long leave: the manager arranges cover; yes → the HR officers record it, no → the approver.
fn cover_plan(w: &World) -> Value {
    json!([
        {"title": "ترتيب بديل لـ{employee}", "details": "Synthetic details",
         "assignee": {"kind": "SUBJECT_MANAGER"}, "due": {"kind": "AFTER_EVENT", "days": 2},
         "condition": {"field": "request.days", "op": "gte", "value": 10},
         "result_fields": [
            {"key": "f1", "field_type": "YES_NO", "label_ar": "وُجد بديل", "label_en": "Cover found", "required": true},
            {"key": "f2", "field_type": "SHORT_TEXT", "label_ar": "ملاحظة", "label_en": "Note"}],
         "result_to": [{"kind": "REQUESTER"}]},
        {"title": "Record the cover", "assignee": {"kind": "ROLE", "role_id": w.officer_role},
         "due": {"kind": "AFTER_EVENT", "days": 1}, "after": {"line": 0},
         "condition": {"field": "result.f1", "op": "eq", "value": true}},
        {"title": "Decide without cover", "assignee": {"kind": "LAST_APPROVER"},
         "due": {"kind": "AFTER_EVENT", "days": 1}, "after": {"line": 0},
         "condition": {"field": "result.f1", "op": "eq", "value": false}}
    ])
}

async fn list(w: &World, who: &Principal, view: TaskView) -> Vec<TaskListItem> {
    tasks::tasks::list(
        &w.module,
        &caller(who),
        TaskFilter {
            view: Some(view),
            include_closed: true,
            ..TaskFilter::default()
        },
        &PageRequest::new(Some(200), None).unwrap(),
    )
    .await
    .unwrap()
    .items
}

async fn done(
    w: &World,
    who: &Principal,
    id: Uuid,
    result: Option<Value>,
) -> Result<tasks::model::Task, AppError> {
    let input = TaskDoneInput {
        result,
        ..TaskDoneInput::default()
    };
    tasks::actions::done(&w.module, &caller(who), id, &input).await
}

async fn log(w: &World, source_ref: Uuid) -> Vec<TaskRuleRun> {
    let filter = RunFilter {
        rule_id: None,
        source_ref: Some(source_ref),
    };
    tasks::runs::list(
        &w.module,
        &caller(&w.admin),
        filter,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap()
    .items
}

fn outcomes(run: &TaskRuleRun) -> Vec<TaskRuleStepOutcome> {
    run.steps.iter().map(|step| step.outcome).collect()
}

async fn done_notices(w: &World) -> Vec<(Uuid, Value)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT recipient_membership_id, params FROM notifications WHERE tenant_id = $1 AND kind = 'TASK_DONE'",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn the_answer_of_a_task_decides_which_task_opens_next_and_for_whom() {
    use TaskRuleStepOutcome::{ConditionFalse, NotReached, Opened, Waiting};
    let w = world().await;
    let plan = rule(&w, &["leave"], cover_plan(&w)).await.unwrap();

    // Three days: the condition on the request's data does not hold.
    let short = leave(&w, 3).await;
    assert!(list(&w, &w.manager, TaskView::Mine).await.is_empty());
    let runs = log(&w, short).await;
    assert_eq!(runs[0].outcome, TaskRuleRunOutcome::Matched);
    assert_eq!(
        outcomes(&runs[0]),
        vec![ConditionFalse, NotReached, NotReached]
    );

    // Twelve days: the direct manager gets the first task, and only that one opens.
    let long = leave(&w, 12).await;
    let mine = list(&w, &w.manager, TaskView::Mine).await;
    assert_eq!(mine.len(), 1);
    assert!(mine[0].asks_result);
    assert_eq!(
        outcomes(&log(&w, long).await[0]),
        vec![Opened, Waiting, Waiting]
    );

    // Without the required answer, or with a wrong one, nothing changes.
    let first = mine[0].id;
    let missing = done(&w, &w.manager, first, None).await.unwrap_err();
    assert_eq!(missing.code, ErrorCode::ValidationFailed);
    assert_eq!(details(&missing), vec![pair("result.f1", "REQUIRED")]);
    let wrong = done(&w, &w.manager, first, Some(json!({"f1": "maybe"})))
        .await
        .unwrap_err();
    assert_eq!(details(&wrong), vec![pair("result.f1", "INVALID_VALUE")]);
    assert_eq!(
        list(&w, &w.manager, TaskView::Mine).await[0].state,
        TaskState::Open
    );

    // HR cuts the rule down while the plan runs: the running plan keeps its own lines.
    let mut edited = rule_input(
        &["leave"],
        json!([{"title": "Other work", "assignee": {"kind": "SUBJECT"},
                "due": {"kind": "AFTER_EVENT", "days": 1}}]),
    );
    edited.enabled = Some(false);
    tasks::rules::update(&w.module, &caller(&w.admin), &meta(), plan.id, &edited)
        .await
        .unwrap();

    let closed = done(
        &w,
        &w.manager,
        first,
        Some(json!({"f1": true, "f2": SECRET})),
    )
    .await
    .unwrap();
    assert_eq!(closed.state, TaskState::Done);
    assert_eq!(closed.result, Some(json!({"f1": true, "f2": SECRET})));
    drain(&w).await;

    // «Yes»: the officers' pool gets the second task, nobody gets the third.
    let pool = list(&w, &w.officer, TaskView::Mine).await;
    assert_eq!(pool.len(), 1);
    assert!(list(&w, &w.admin, TaskView::Mine).await.is_empty());
    let next = tasks::tasks::get(&w.module, &caller(&w.officer), pool[0].id)
        .await
        .unwrap();
    assert_eq!(next.previous_results.len(), 1);
    assert_eq!(next.previous_results[0].task_id, first);
    assert_eq!(
        next.previous_results[0].result,
        json!({"f1": true, "f2": SECRET})
    );
    let runs = log(&w, long).await;
    assert_eq!(outcomes(&runs[0]), vec![Opened, Opened, ConditionFalse]);
    assert_eq!(runs[0].steps[0].task_state, Some(TaskState::Done));
    // The log tells what happened, never an answer or a name.
    let text = serde_json::to_string(&runs).unwrap();
    assert!(!text.contains(SECRET) && !text.contains("موظف"));

    // The same events again change nothing.
    approve(&w, long, Some("leave")).await;
    publish(
        &w,
        DomainEvent::new(tasks::engine::TASK_CLOSED, json!({"task_id": first})),
    )
    .await;
    drain(&w).await;
    assert_eq!(list(&w, &w.officer, TaskView::Mine).await.len(), 1);
    assert_eq!(list(&w, &w.manager, TaskView::Mine).await.len(), 1);

    // The receiver was told once, without the answer.
    let notices = done_notices(&w).await;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].0, w.staff.membership_id);
    assert!(!notices[0].1.to_string().contains(SECRET));

    // A step after it was decided on the answer: the task does not reopen.
    let admin = tasks::tasks::get(&w.module, &caller(&w.admin), first)
        .await
        .unwrap();
    assert!(!admin.actions.reopen);
    let again = TaskActionInput {
        reason: Some("again".into()),
        version: None,
    };
    let refused = tasks::actions::reopen(&w.module, &caller(&w.admin), &meta(), first, &again)
        .await
        .unwrap_err();
    assert_eq!(details(&refused), vec![pair("task", "NOT_REOPENABLE")]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_receiver_reads_the_result_and_nothing_more_and_nobody_else_reads_it() {
    let w = world().await;
    rule(&w, &["leave"], cover_plan(&w)).await.unwrap();
    leave(&w, 12).await;
    let task = list(&w, &w.manager, TaskView::Mine).await[0].id;
    let page = PageRequest::new(None, None).unwrap();

    // Before it is done the requester sees nothing of it.
    let early = tasks::tasks::get(&w.module, &caller(&w.staff), task).await;
    assert_eq!(early.unwrap_err().code, ErrorCode::NotFound);
    done(
        &w,
        &w.manager,
        task,
        Some(json!({"f1": false, "f2": SECRET})),
    )
    .await
    .unwrap();
    drain(&w).await;

    let received = list(&w, &w.staff, TaskView::Received).await;
    assert_eq!(received.iter().map(|t| t.id).collect::<Vec<_>>(), [task]);
    let seen = tasks::tasks::get(&w.module, &caller(&w.staff), task)
        .await
        .unwrap();
    assert_eq!(seen.result, Some(json!({"f1": false, "f2": SECRET})));
    assert_eq!(seen.result_fields.len(), 2);
    assert!(seen.details.is_none() && seen.assignee.is_none() && seen.record.is_none());
    assert!(!seen.actions.comment);
    let staff = caller(&w.staff);
    let comments = tasks::comments::list(&w.module, &staff, task, &page).await;
    assert_eq!(comments.unwrap_err().code, ErrorCode::NotFound);
    let events = tasks::tasks::events(&w.module, &staff, task, &page).await;
    assert_eq!(events.unwrap_err().code, ErrorCode::NotFound);

    // A colleague: no task, no result, no hint.
    assert!(list(&w, &w.other, TaskView::Received).await.is_empty());
    let hidden = tasks::tasks::get(&w.module, &caller(&w.other), task).await;
    assert_eq!(hidden.unwrap_err().code, ErrorCode::NotFound);

    // «No» opens the other branch. Nobody approved this request, so HR admin gets it, and the log
    // says why.
    let fallback = list(&w, &w.admin, TaskView::Mine).await;
    assert_eq!(fallback.len(), 1);
    assert!(list(&w, &w.officer, TaskView::Mine).await.is_empty());
    let filter = RunFilter::default();
    let runs = tasks::runs::list(&w.module, &caller(&w.admin), filter, &page)
        .await
        .unwrap()
        .items;
    assert_eq!(
        outcomes(&runs[0])[1..],
        [
            TaskRuleStepOutcome::ConditionFalse,
            TaskRuleStepOutcome::Opened
        ]
    );
    assert_eq!(
        runs[0].steps[2].note,
        Some(TaskRuleStepNote::AssigneeFallback)
    );

    // The log needs `tasks.rule.manage`.
    for who in [&w.officer, &w.manager, &w.staff] {
        let refused = tasks::runs::list(&w.module, &caller(who), filter, &page).await;
        assert_eq!(refused.unwrap_err().code, ErrorCode::Forbidden);
    }

    // Another company: its HR admin sees no run, no task, no result.
    let tenant = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let foreign = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let theirs = tasks::runs::list(&w.module, &caller(&foreign), filter, &page)
        .await
        .unwrap();
    assert!(theirs.items.is_empty());
    let hidden = tasks::tasks::get(&w.module, &caller(&foreign), task).await;
    assert_eq!(hidden.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn any_request_type_opens_its_own_tasks_and_an_unnamed_type_opens_none() {
    let w = world().await;
    let types = [
        ("leave", Some("leave")),
        ("loan", Some("loans")),
        ("letter", Some("letters")),
        ("custody", Some("custody")),
        ("c_synthetic", None),
    ];
    let line = |title: &str| {
        json!([{"title": title, "assignee": {"kind": "PERSON", "membership_id": w.other.membership_id},
                "due": {"kind": "AFTER_EVENT", "days": 1}}])
    };
    for (code, _) in types {
        rule(&w, &[code], line(&format!("Follow {code}")))
            .await
            .unwrap();
    }
    for (index, (code, module)) in types.into_iter().enumerate() {
        let id = request(&w, code, module, "APPROVED", w.staff_employee, json!({})).await;
        approve(&w, id, module).await;
        let tasks = list(&w, &w.other, TaskView::Mine).await;
        assert_eq!(tasks.len(), index + 1, "{code}");
        assert_eq!(tasks[0].title, format!("Follow {code}"));
        // The rules of the other types leave no row about this request.
        assert_eq!(log(&w, id).await.len(), 1);
    }
    let unnamed = request(
        &w,
        "overtime",
        Some("time"),
        "APPROVED",
        w.staff_employee,
        json!({}),
    )
    .await;
    approve(&w, unnamed, Some("time")).await;
    assert_eq!(list(&w, &w.other, TaskView::Mine).await.len(), types.len());
    assert!(log(&w, unnamed).await.is_empty());

    // The request designer asks for the rules of one type.
    let of_type = tasks::rules::list(&w.module, &caller(&w.admin), Some("custody"))
        .await
        .unwrap();
    assert_eq!(of_type.items.len(), 1);

    // A rule of the right type whose own condition fails says which part.
    let mut big = rule_input(&["loan"], line("Big loan"));
    big.condition.as_mut().unwrap().min_amount = Some(kernel::Money::from_halalas(1_000_000));
    tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &big)
        .await
        .unwrap();
    let small = request(
        &w,
        "loan",
        Some("loans"),
        "APPROVED",
        w.staff_employee,
        json!({"principal": 500_000}),
    )
    .await;
    approve(&w, small, Some("loans")).await;
    let runs = log(&w, small).await;
    let failed = runs
        .iter()
        .find(|run| run.outcome == TaskRuleRunOutcome::NotMatched)
        .unwrap();
    assert_eq!(failed.mismatch, Some(TaskRuleMismatch::Amount));
    assert!(failed.steps.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_cancelled_task_or_request_stops_the_plan_and_a_missing_manager_falls_back() {
    use TaskRuleStepOutcome::{NotReached, Opened, SourceCancelled};
    let w = world().await;
    rule(&w, &["leave"], cover_plan(&w)).await.unwrap();

    // A manager without a manager of his own: HR admin gets the task, with a note in the log.
    let facts = json!({"days": 20});
    let own = request(
        &w,
        "leave",
        Some("leave"),
        "APPROVED",
        w.manager_employee,
        facts.clone(),
    )
    .await;
    approve(&w, own, Some("leave")).await;
    let task = list(&w, &w.admin, TaskView::Mine).await[0].id;
    let runs = log(&w, own).await;
    assert_eq!(
        runs[0].steps[0].note,
        Some(TaskRuleStepNote::AssigneeFallback)
    );

    // HR cancels that task: what comes after it does not open.
    let why = TaskActionInput {
        reason: Some("not needed".into()),
        version: None,
    };
    tasks::actions::cancel(&w.module, &caller(&w.admin), &meta(), task, &why)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(
        outcomes(&log(&w, own).await[0]),
        vec![Opened, NotReached, NotReached]
    );

    // The request is no longer approved when the task closes: the plan stops there.
    let gone = request(
        &w,
        "leave",
        Some("leave"),
        "CANCELLED",
        w.staff_employee,
        facts,
    )
    .await;
    approve(&w, gone, Some("leave")).await;
    let task = list(&w, &w.manager, TaskView::Mine).await[0].id;
    done(&w, &w.manager, task, Some(json!({"f1": true})))
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(
        outcomes(&log(&w, gone).await[0]),
        vec![Opened, SourceCancelled, SourceCancelled]
    );
    assert!(list(&w, &w.officer, TaskView::Mine).await.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_plan_that_cannot_work_is_refused_with_the_place_of_the_mistake() {
    let w = world().await;
    let line = |extra: Value| {
        let mut line = json!({"title": "Synthetic step", "assignee": {"kind": "SUBJECT"},
                              "due": {"kind": "AFTER_EVENT", "days": 1}});
        line.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        line
    };
    let asks = json!({"result_fields": [{"key": "f1", "field_type": "SINGLE_CHOICE", "label_ar": "س", "label_en": "x",
        "options": [{"code": "o1", "label_ar": "أ", "label_en": "a"}, {"code": "o2", "label_ar": "ب", "label_en": "b"}]}]});
    let on = |field: &str, value: &str| json!({"after": {"line": 0}, "condition": {"field": field, "op": "eq", "value": value}});
    let cases = [
        // A line after itself or after a later line would loop.
        (
            json!([line(json!({"after": {"line": 0}}))]),
            "lines[0].after.line",
            "NOT_ABOVE",
        ),
        (
            json!([
                line(json!({"after": {"line": 1}})),
                line(json!({"after": {"line": 0}}))
            ]),
            "lines[0].after.line",
            "NOT_ABOVE",
        ),
        (
            json!([line(json!({"after": {"line": -1}}))]),
            "lines[0].after.line",
            "NOT_ABOVE",
        ),
        (
            json!([line(asks.clone()), line(on("result.f9", "o1"))]),
            "lines[1].condition",
            "UNKNOWN_FIELD",
        ),
        (
            json!([line(asks.clone()), line(on("result.f1", "o7"))]),
            "lines[1].condition",
            "UNKNOWN_FIELD",
        ),
        (
            json!([line(
                json!({"condition": {"field": "result.f1", "op": "eq", "value": "o1"}})
            )]),
            "lines[0].condition",
            "RESULT_NOT_ALLOWED",
        ),
        (
            json!([line(
                json!({"result_to": [{"kind": "PERSON", "membership_id": Uuid::now_v7()}]})
            )]),
            "lines[0].result_to[0].membership_id",
            "NOT_FOUND",
        ),
        // A name no leave request carries: misspelled, or of another type.
        (
            json!([line(
                json!({"condition": {"field": "request.dayz", "op": "gte", "value": 10}})
            )]),
            "lines[0].condition",
            "UNKNOWN_FIELD",
        ),
        (
            json!([
                line(asks.clone()),
                line(json!({"after": {"line": 0}, "condition": {"all": [
                    {"field": "result.f1", "op": "eq", "value": "o1"},
                    {"field": "request.principal", "op": "gte", "value": 10}]}}))
            ]),
            "lines[1].condition",
            "UNKNOWN_FIELD",
        ),
    ];
    for (lines, field, code) in cases {
        let refused = rule(&w, &["leave"], lines).await.unwrap_err();
        assert_eq!(details(&refused), vec![pair(field, code)]);
    }
    rule(
        &w,
        &["leave"],
        json!([line(asks.clone()), line(on("result.f1", "o2"))]),
    )
    .await
    .unwrap();

    // The same name fits where a type carries it: every request, or the types named.
    let asked = |name: &str| {
        json!([line(
            json!({"condition": {"field": name, "op": "gte", "value": 10}})
        )])
    };
    rule(&w, &[], asked("request.principal")).await.unwrap();
    rule(&w, &["leave", "loan"], asked("request.principal"))
        .await
        .unwrap();
    let refused = rule(&w, &[], asked("request.principle")).await;
    assert_eq!(
        details(&refused.unwrap_err()),
        vec![pair("lines[0].condition", "UNKNOWN_FIELD")]
    );
    let mut of_leave = rule_input(&[], asked("request.principal"));
    of_leave.event_code = "LEAVE_APPROVED".into();
    let refused = tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &of_leave).await;
    assert_eq!(
        details(&refused.unwrap_err()),
        vec![pair("lines[0].condition", "UNKNOWN_FIELD")]
    );
    // A company type without a form takes any name from its requester, so none is refused.
    request(&w, "c_free", None, "APPROVED", w.staff_employee, json!({})).await;
    rule(&w, &["c_free"], asked("request.wish")).await.unwrap();

    // A task closed by its record has nobody to answer.
    let mut by_record = rule_input(&[], json!([line(asks)]));
    by_record.event_code = "LOAN_APPROVED".into();
    let refused = tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &by_record)
        .await
        .unwrap_err();
    assert_eq!(
        details(&refused),
        vec![pair("lines[0].result_fields", "NOT_ALLOWED")]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_task_type_of_the_company_asks_its_own_questions() {
    let w = world().await;
    let template: tasks::model::TaskTemplateInput = serde_json::from_value(json!({
        "name_ar": "تسليم جهاز", "name_en": "Hand over a device", "title_pattern": "Hand over a device",
        "checklist": ["Check the charger"],
        "result_fields": [{"field_type": "SHORT_TEXT", "label_ar": "الرقم", "label_en": "Number", "required": true}],
    }))
    .unwrap();
    let template = tasks::templates::create(&w.module, &caller(&w.admin), &meta(), &template)
        .await
        .unwrap();
    assert_eq!(template.result_fields[0].key(), "f1");

    // A rule line takes the checklist and the questions of the type.
    rule(
        &w,
        &["custody"],
        json!([{"template_id": template.id, "assignee": {"kind": "SUBJECT_MANAGER"},
                "due": {"kind": "AFTER_EVENT", "days": 1}}]),
    )
    .await
    .unwrap();
    let id = request(
        &w,
        "custody",
        Some("custody"),
        "APPROVED",
        w.staff_employee,
        json!({}),
    )
    .await;
    approve(&w, id, Some("custody")).await;
    let task = list(&w, &w.manager, TaskView::Mine).await[0].id;
    let result = Some(json!({"f1": "SYN-1"}));
    let early = done(&w, &w.manager, task, result.clone())
        .await
        .unwrap_err();
    assert_eq!(details(&early), vec![pair("task", "NEEDS_CHECKLIST")]);
    let open = tasks::tasks::get(&w.module, &caller(&w.manager), task)
        .await
        .unwrap();
    let ticked = tasks::checklist::tick(
        &w.module,
        &caller(&w.manager),
        task,
        open.checklist[0].id,
        &TaskChecklistTickInput { done: true },
    )
    .await
    .unwrap();
    // The last tick cannot answer, so it does not close the task.
    assert_eq!(ticked.state, TaskState::Open);
    done(&w, &w.manager, task, result.clone()).await.unwrap();
    drain(&w).await;

    // Nothing comes after it: HR may reopen it, and the earlier answer is still there.
    let why = TaskActionInput {
        reason: Some("wrong number".into()),
        version: None,
    };
    let reopened = tasks::actions::reopen(&w.module, &caller(&w.admin), &meta(), task, &why)
        .await
        .unwrap();
    assert_eq!(reopened.state, TaskState::Open);
    assert_eq!(reopened.result, result);

    // A manual task of the same type asks the same; one without a type takes no result.
    let manual = |template: Option<Uuid>| tasks::model::NewTaskInput {
        title: "Synthetic manual task".into(),
        assignee_membership_id: Some(w.staff.membership_id),
        template_id: template,
        ..tasks::model::NewTaskInput::default()
    };
    let typed = tasks::tasks::create(&w.module, &caller(&w.staff), &manual(Some(template.id)))
        .await
        .unwrap();
    assert_eq!(typed.result_fields, template.result_fields);
    let plain = tasks::tasks::create(&w.module, &caller(&w.staff), &manual(None))
        .await
        .unwrap();
    let refused = done(&w, &w.staff, plain.id, result).await.unwrap_err();
    assert_eq!(details(&refused), vec![pair("result", "NOT_ALLOWED")]);
    done(&w, &w.staff, plain.id, None).await.unwrap();
    w.db.drop_database().await;
}

/// Waits until two sessions of this database stand in front of a lock.
async fn two_wait(w: &World) {
    let admin = w.db.admin_pool().await;
    for _ in 0..400 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND wait_event_type = 'Lock'",
        )
        .bind(w.db.name())
        .fetch_one(&admin)
        .await
        .unwrap();
        if waiting >= 2 {
            admin.close().await;
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the two sessions never met at the lock");
}

#[tokio::test]
async fn two_closings_at_the_same_moment_open_the_next_step_once() {
    let w = world().await;
    let mut plan = cover_plan(&w);
    // Without receivers the two jobs below meet at the new task itself, not earlier.
    plan[0].as_object_mut().unwrap().remove("result_to");
    rule(&w, &["leave"], plan).await.unwrap();
    let source = leave(&w, 12).await;
    let task = list(&w, &w.manager, TaskView::Mine).await[0].id;
    let t = *w.tenant.tenant_id.as_uuid();

    // Two windows close the task with opposite answers. The test holds the row until both wait.
    let mut gate = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM tasks WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(t)
        .bind(task)
        .execute(&mut *gate)
        .await
        .unwrap();
    let (yes, no, ()) = tokio::join!(
        done(&w, &w.manager, task, Some(json!({"f1": true}))),
        done(&w, &w.manager, task, Some(json!({"f1": false}))),
        async {
            two_wait(&w).await;
            gate.commit().await.unwrap();
        }
    );
    assert!(yes.is_ok() != no.is_ok(), "exactly one closing");
    let said_yes = yes.is_ok();
    let refused = if said_yes { no } else { yes }.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(details(&refused), vec![pair("task", "STATE_CHANGED")]);
    let closed = tasks::tasks::get(&w.module, &caller(&w.manager), task)
        .await
        .unwrap();
    assert_eq!(closed.result, Some(json!({"f1": said_yes})));

    // The closing is delivered twice, to two workers that decide the next step side by side.
    publish(
        &w,
        DomainEvent::new(tasks::engine::TASK_CLOSED, json!({"task_id": task})),
    )
    .await;
    let dispatched = worker(&w, "dispatch", 10).run_once().await.unwrap();
    assert_eq!(dispatched, 2, "one event of the closing, one repeated");
    let mut gate = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    // Both stop at the number of the new task: each has already found the step undecided.
    sqlx::query("SELECT last_value FROM task_counters WHERE tenant_id = $1 FOR UPDATE")
        .bind(t)
        .execute(&mut *gate)
        .await
        .unwrap();
    let (first, second) = (worker(&w, "first", 1), worker(&w, "second", 1));
    let (one, two, ()) = tokio::join!(first.run_once(), second.run_once(), async {
        two_wait(&w).await;
        gate.commit().await.unwrap();
    });
    assert_eq!((one.unwrap(), two.unwrap()), (1, 1));
    drain(&w).await;

    // One next task, on the branch of the answer that was kept.
    let officers = list(&w, &w.officer, TaskView::Mine).await.len();
    let admins = list(&w, &w.admin, TaskView::Mine).await.len();
    assert_eq!(
        (officers, admins),
        if said_yes { (1, 0) } else { (0, 1) },
        "the next step opens once"
    );
    let runs = log(&w, source).await;
    assert_eq!(runs.len(), 1);
    let opened = |step: &TaskRuleStepOutcome| *step == TaskRuleStepOutcome::Opened;
    assert_eq!(outcomes(&runs[0]).iter().filter(|s| opened(s)).count(), 2);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_requester_and_the_approvers_see_two_numbers_and_nobody_else_does() {
    let w = world().await;
    rule(&w, &["leave"], cover_plan(&w)).await.unwrap();
    let short = leave(&w, 3).await;
    let source = leave(&w, 12).await;
    let of = async |who: &Principal, request: Uuid| {
        tasks::runs::progress(&w.module, &caller(who), request).await
    };
    let numbers = |progress| serde_json::to_value::<tasks::model::TaskProgress>(progress).unwrap();

    // No task opened: 0 of 0.
    let none = of(&w.staff, short).await.unwrap();
    assert_eq!(numbers(none), json!({"done": 0, "total": 0}));
    let start = of(&w.staff, source).await.unwrap();
    assert_eq!(numbers(start), json!({"done": 0, "total": 1}));
    let task = list(&w, &w.manager, TaskView::Mine).await[0].id;
    done(&w, &w.manager, task, Some(json!({"f1": true})))
        .await
        .unwrap();
    drain(&w).await;
    // The whole answer is the two numbers; the requester and the rule manager read the same.
    for who in [&w.staff, &w.admin] {
        let now = of(who, source).await.unwrap();
        assert_eq!(numbers(now), json!({"done": 1, "total": 2}));
    }

    // A colleague, HR without the right, and the doer of a task are no party to the request.
    for who in [&w.other, &w.officer, &w.manager] {
        let refused = of(who, source).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::Forbidden);
    }
    // Once he has approved it, the colleague sees the numbers of this request and of no other.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO approval_history (tenant_id, request_id, round, step, event, actor_membership_id) \
         VALUES ($1, $2, 1, 1, 'APPROVE', $3)",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(source)
    .bind(w.other.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let approver = of(&w.other, source).await.unwrap();
    assert_eq!(numbers(approver), json!({"done": 1, "total": 2}));
    let refused = of(&w.other, short).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    // The person a request is about, when someone else sent it, is no party by that alone.
    let about = request(
        &w,
        "leave",
        Some("leave"),
        "APPROVED",
        w.manager_employee,
        json!({"days": 3}),
    )
    .await;
    let refused = of(&w.manager, about).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    // An unknown request looks like someone else's, except to who may read every run.
    let unknown = Uuid::now_v7();
    let refused = of(&w.staff, unknown).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let missing = of(&w.admin, unknown).await.unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);

    // Another company: not even its HR admin finds this request.
    let tenant = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let foreign = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let hidden = of(&foreign, source).await.unwrap_err();
    assert_eq!(hidden.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_whole_answer_to_a_receiver_holds_the_result_and_nothing_about_the_task() {
    let w = world().await;
    let mut input = rule_input(
        &["leave"],
        json!([{"title": "Find a replacement", "details": "Synthetic details", "priority": "URGENT",
            "assignee": {"kind": "SUBJECT_MANAGER"}, "due": {"kind": "AFTER_EVENT", "days": 2},
            "checklist": ["Ask the team"],
            "result_fields": [
                {"key": "f1", "field_type": "YES_NO", "label_ar": "وُجد", "label_en": "Found", "required": true}],
            "result_to": [{"kind": "REQUESTER"}, {"kind": "ROLE", "role_id": w.officer_role}]}]),
    );
    input.escalation_days = Some(1);
    tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &input)
        .await
        .unwrap();
    leave(&w, 12).await;
    let mine = list(&w, &w.manager, TaskView::Mine).await;
    let id = mine[0].id;
    assert!(!mine[0].result_only && mine[0].subject.is_some() && mine[0].due_on.is_some());
    let full = tasks::tasks::get(&w.module, &caller(&w.manager), id)
        .await
        .unwrap();
    assert!(!full.result_only);
    tasks::checklist::tick(
        &w.module,
        &caller(&w.manager),
        id,
        full.checklist[0].id,
        &TaskChecklistTickInput { done: true },
    )
    .await
    .unwrap();
    done(&w, &w.manager, id, Some(json!({"f1": true})))
        .await
        .unwrap();
    drain(&w).await;

    // The row, field by field: what is not listed here is not in the answer.
    let row = serde_json::to_value(&list(&w, &w.staff, TaskView::Received).await[0]).unwrap();
    let number = row["number"].clone();
    let expected_row = json!({
        "id": id, "number": number, "title": "Find a replacement", "title_key": null, "state": "DONE",
        "priority": "NORMAL", "source": "MANUAL", "record": null, "subject": null, "assignee": null,
        "pool_role": null, "in_pool": false, "due_on": null, "due_at": null, "overdue_days": null,
        "due_soon": false, "proof_mode": "SELF", "proof_state": null, "closed_as": null,
        "waiting_reason": null, "checklist_total": 0, "checklist_done": 0, "series_id": null,
        "created_at": row["created_at"], "updated_at": row["updated_at"], "version": row["version"],
        "asks_result": true, "result_only": true,
    });
    assert_eq!(row, expected_row);

    // The task itself: the same, who closed it, and the result.
    let seen = tasks::tasks::get(&w.module, &caller(&w.staff), id)
        .await
        .unwrap();
    let seen = serde_json::to_value(&seen).unwrap();
    assert_eq!(
        seen["closed_by"]["membership_id"],
        json!(w.manager.membership_id)
    );
    let expected = json!({
        "id": id, "number": number, "title": "Find a replacement", "title_key": null, "details": null,
        "state": "DONE", "priority": "NORMAL", "source": "MANUAL", "record": null, "record_summary": null,
        "subject": null, "requester": null, "creator": null, "rule": null, "template_id": null,
        "series_id": null, "assignee": null, "pool_role": null, "in_pool": false, "due_on": null,
        "due_at": null, "overdue_days": null, "due_soon": false, "proof_mode": "SELF", "proof_state": null,
        "closed_as": null, "closed_at": seen["closed_at"], "closed_by": seen["closed_by"],
        "close_reason": null, "waiting_reason": null, "reassign_allowed": false, "last_reminded_at": null,
        "checklist": [], "checklist_total": 0, "checklist_done": 0,
        "actions": serde_json::to_value(tasks::model::TaskActions::default()).unwrap(),
        "created_at": seen["created_at"], "updated_at": seen["updated_at"], "version": seen["version"],
        "result_fields": seen["result_fields"], "result": {"f1": true}, "result_only": true,
    });
    assert_eq!(seen, expected);

    // HR reads tasks by right, but this list stays a list of results.
    let officer = list(&w, &w.officer, TaskView::Received).await;
    assert_eq!(officer.len(), 1);
    assert!(officer[0].result_only && officer[0].subject.is_none());
    let by_right = tasks::tasks::get(&w.module, &caller(&w.officer), id)
        .await
        .unwrap();
    assert!(!by_right.result_only && by_right.subject.is_some());

    // The notice carries the number: not the employee, not the due date.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let notices: Vec<(Option<Uuid>, Value)> = sqlx::query_as(
        "SELECT employee_id, params FROM notifications WHERE tenant_id = $1 AND kind = 'TASK_DONE'",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(notices.len(), 2);
    for notice in notices {
        assert_eq!(notice, (None, json!({"task_number": number})));
    }

    // Searching and filtering tell nothing the rows hide.
    let page = PageRequest::new(None, None).unwrap();
    let find = async |filter: TaskFilter| {
        let filter = TaskFilter {
            view: Some(TaskView::Received),
            ..filter
        };
        tasks::tasks::list(&w.module, &caller(&w.staff), filter, &page).await
    };
    let by = |q: &str| TaskFilter {
        q: Some(q.to_owned()),
        ..TaskFilter::default()
    };
    // The employee's name; the same search finds the task for his manager, who sees the name.
    assert!(find(by("تجريبي")).await.unwrap().items.is_empty());
    let manager_finds = TaskFilter {
        include_closed: true,
        ..by("تجريبي")
    };
    let found = tasks::tasks::list(&w.module, &caller(&w.manager), manager_finds, &page).await;
    assert_eq!(found.unwrap().items.len(), 1);
    assert_eq!(
        find(by(number.as_str().unwrap()))
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    let hidden = TaskFilter {
        priority: Some(tasks::model::TaskPriority::Urgent),
        assignee_membership_id: Some(w.manager.membership_id),
        subject_employee_id: Some(w.staff_employee),
        due: Some(tasks::model::TaskDueFilter::Overdue),
        ..TaskFilter::default()
    };
    let refused = find(hidden).await.unwrap_err();
    assert_eq!(
        details(&refused),
        vec![
            pair("priority", "NOT_ALLOWED"),
            pair("due", "NOT_ALLOWED"),
            pair("assignee_membership_id", "NOT_ALLOWED"),
            pair("subject_employee_id", "NOT_ALLOWED"),
        ]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_rules_of_a_request_type_include_those_of_its_own_event() {
    let w = world().await;
    let mut input = rule_input(
        &[],
        json!([{"title": "Hand over the work", "assignee": {"kind": "SUBJECT"},
                "due": {"kind": "AFTER_EVENT", "days": 1}}]),
    );
    let every_request = tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &input)
        .await
        .unwrap()
        .id;
    input.event_code = "LEAVE_APPROVED".into();
    let every_leave = tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &input)
        .await
        .unwrap()
        .id;
    let of = async |code: &str| {
        tasks::rules::list(&w.module, &caller(&w.admin), Some(code))
            .await
            .unwrap()
            .items
            .iter()
            .map(|rule| rule.id)
            .collect::<Vec<_>>()
    };
    // Before the first leave request (the type has no row yet) and after it.
    let before = of("leave").await;
    let source = leave(&w, 3).await;
    let after = of("leave").await;
    assert_eq!(before, after);
    assert!(after.contains(&every_request) && after.contains(&every_leave));
    for other in ["letter", "c_unknown"] {
        let rules = of(other).await;
        assert!(rules.contains(&every_request) && !rules.contains(&every_leave));
    }
    // The list says what happens: both rules ran for the leave.
    let mut ran: Vec<Uuid> = log(&w, source)
        .await
        .iter()
        .map(|run| run.rule.id)
        .collect();
    let mut both = vec![every_request, every_leave];
    ran.retain(|id| both.contains(id));
    ran.sort_unstable();
    both.sort_unstable();
    assert_eq!(ran, both);
    w.db.drop_database().await;
}

/// T-0221: the leave module says that an approved leave was taken back. Nobody has to finish what
/// was opened for it; what is done stays done, and the tasks of another leave are not touched.
#[tokio::test]
async fn a_leave_taken_back_cancels_its_open_tasks_only() {
    let w = world().await;
    let hand_over = json!([
        {"title": "Hand over the work", "assignee": {"kind": "SUBJECT_MANAGER"},
         "due": {"kind": "AFTER_EVENT", "days": 1}},
        {"title": "Return the laptop", "assignee": {"kind": "SUBJECT_MANAGER"},
         "due": {"kind": "AFTER_EVENT", "days": 1}}]);
    rule(&w, &["leave"], hand_over).await.unwrap();
    let wrong = leave(&w, 3).await;
    let first = list(&w, &w.manager, TaskView::Mine).await;
    assert_eq!(first.len(), 2);
    done(&w, &w.manager, first[0].id, None).await.unwrap();
    drain(&w).await;
    leave(&w, 3).await;

    for _ in 0..2 {
        publish(
            &w,
            DomainEvent::new(
                tasks::engine::RECORD_STATE_CHANGED,
                json!({"record_type": "REQUEST", "record_id": wrong, "state": "CANCELLED", "cancelled": true}),
            ),
        )
        .await;
        drain(&w).await;
    }
    let after = list(&w, &w.manager, TaskView::Mine).await;
    let state = |id: Uuid| after.iter().find(|t| t.id == id).unwrap().state;
    assert_eq!(state(first[0].id), TaskState::Done);
    assert_eq!(state(first[1].id), TaskState::Cancelled);
    let others: Vec<TaskState> = after
        .iter()
        .filter(|t| first.iter().all(|f| f.id != t.id))
        .map(|t| t.state)
        .collect();
    assert_eq!(others.len(), 2);
    assert!(!others.contains(&TaskState::Cancelled));
    w.db.drop_database().await;
}

/// T-0223: a task of the rule «leave approved» hangs on the leave and knows the request only as its
/// source. Either event of a take-back ends it, and neither touches another leave. The request itself
/// stays approved, so it never proves a task.
#[tokio::test]
async fn a_leave_taken_back_ends_the_tasks_that_hang_on_the_leave() {
    let w = world().await;
    let mut input = rule_input(
        &[],
        json!([{"title": "Arrange the handover", "assignee": {"kind": "SUBJECT_MANAGER"},
                "due": {"kind": "AFTER_EVENT", "days": 1}}]),
    );
    input.event_code = "LEAVE_APPROVED".into();
    let rule = tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &input)
        .await
        .unwrap()
        .id;
    // (request, leave) of three approved leaves.
    let mut leaves = Vec::new();
    for _ in 0..3 {
        let facts = json!({"leave_type_code": "annual", "days": 3});
        let request = request(
            &w,
            "leave",
            Some("leave"),
            "APPROVED",
            w.staff_employee,
            facts,
        )
        .await;
        let leave = Uuid::now_v7();
        publish(
            &w,
            DomainEvent::new(
                approvals::REQUEST_APPROVED,
                json!({"request_id": request, "module": "leave", "entity_ref": leave}),
            ),
        )
        .await;
        drain(&w).await;
        leaves.push((request, leave));
    }
    // A task somebody linked to the first request, waiting for a state its approval never reaches.
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let waiting: Uuid = sqlx::query_scalar(
        "INSERT INTO tasks (tenant_id, number, title, source, record_type, record_id, creator_membership_id, \
           assignee_membership_id, proof_mode, proof_state) \
         VALUES ($1, 'TSK-2026-900001', 'Synthetic wait', 'MANUAL', 'REQUEST', $2, $3, $3, 'RECORD', 'CANCELLED') \
         RETURNING id",
    )
    .bind(t)
    .bind(leaves[0].0)
    .bind(w.admin.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // The states of the rule's tasks in the order of the leaves, and of the waiting task.
    let states = async || {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let mut found: Vec<(String, Option<String>)> = Vec::new();
        for (request, leave) in &leaves {
            found.push(
                sqlx::query_as(
                    "SELECT state, closed_as FROM tasks WHERE tenant_id = $1 AND rule_id = $2 AND source_ref = $3 \
                     AND record_type = 'LEAVE_REQUEST' AND record_id = $4",
                )
                .bind(t)
                .bind(rule)
                .bind(request)
                .bind(leave)
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
            );
        }
        found.push(
            sqlx::query_as("SELECT state, closed_as FROM tasks WHERE tenant_id = $1 AND id = $2")
                .bind(t)
                .bind(waiting)
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
        );
        tx.rollback().await.unwrap();
        found
    };
    let open = || -> (String, Option<String>) { ("OPEN".to_owned(), None) };
    let ended = || ("CANCELLED".to_owned(), Some("SOURCE_CANCELLED".to_owned()));
    assert_eq!(states().await, [open(), open(), open(), open()]);

    let taken_back = async |record_type: &str, id: Uuid| {
        let event = json!({"record_type": record_type, "record_id": id, "state": "CANCELLED", "cancelled": true});
        publish(
            &w,
            DomainEvent::new(tasks::engine::RECORD_STATE_CHANGED, event),
        )
        .await;
        drain(&w).await;
    };
    // The event of the request alone: found by the source, the waiting task is not proven.
    taken_back("REQUEST", leaves[0].0).await;
    assert_eq!(states().await, [ended(), open(), open(), open()]);
    // The event of the leave alone: found by the record.
    taken_back("LEAVE_REQUEST", leaves[1].1).await;
    assert_eq!(states().await, [ended(), ended(), open(), open()]);
    w.db.drop_database().await;
}

// --- T-0230: what the task is about ---------------------------------------------------------------

/// Nobody may open the record; the brief names the request it was asked for.
struct OnlyBriefs;

impl tasks::records::RecordReader for OnlyBriefs {
    fn summary<'a>(
        &'a self,
        _: Caller<'a>,
        link: tasks::model::TaskRecordLink,
    ) -> tasks::records::RecordFuture<'a> {
        Box::pin(async move { tasks::model::TaskRecordSummary::no_access(link) })
    }

    fn request_brief<'a>(
        &'a self,
        _: TenantContext,
        request_id: Uuid,
    ) -> tasks::records::BriefFuture<'a> {
        Box::pin(async move {
            Some(tasks::model::TaskRecordBrief {
                title_ar: request_id.to_string(),
                title_en: request_id.to_string(),
                lines: Vec::new(),
            })
        })
    }
}

/// Who does the work reads what the request is about, though he may not open it; somebody who only
/// looks at the task gets no more than his own rights give him.
#[tokio::test]
async fn whoever_does_the_task_reads_what_it_is_about() {
    let w = world().await;
    let in_stock = json!([{"title": "Is it in stock?", "assignee": {"kind": "SUBJECT_MANAGER"},
        "due": {"kind": "AFTER_EVENT", "days": 1}}]);
    rule(&w, &["leave"], in_stock).await.unwrap();
    let request = leave(&w, 3).await;
    let task = list(&w, &w.manager, TaskView::Mine).await[0].id;
    let module = Tasks::new(
        w.db.app_user().clone(),
        w.clock.clone(),
        Arc::new(OnlyBriefs),
    );
    let brief_for = async |who: &Principal| {
        let summary = tasks::tasks::get(&module, &caller(who), task)
            .await
            .unwrap()
            .record_summary
            .unwrap();
        assert!(!summary.access && summary.state.is_none());
        summary.brief.map(|brief| brief.title_en)
    };
    assert_eq!(brief_for(&w.manager).await, Some(request.to_string()));
    assert_eq!(brief_for(&w.admin).await, None);
    w.db.drop_database().await;
}
