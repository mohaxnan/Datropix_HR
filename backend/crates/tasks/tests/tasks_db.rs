//! T-0148 tasks against a real PostgreSQL (TestDb), spec 11 §13 acceptance checks: the rule engine
//! is idempotent under a re-delivered event and keeps the four people apart (Rule S); a record-proven
//! task refuses a manual done (409 NEEDS_PROOF) and closes only by its record's state (Rule P) or the
//! audited override; a pool take is first-come under concurrency; D6 assignment limits; checklist
//! close and reopen window; overdue / escalation with a fixed clock in the company's timezone;
//! comments never reach notifications; repeating tasks; D3 record facts hidden; a cancelled source
//! cancels its tasks. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use db::testing::TestDb;
use jobs::{DomainEvent, Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use serde_json::json;
use tasks::Tasks;
use tasks::model::{
    NewTaskInput, TaskActionInput, TaskAssigneeKind, TaskAssigneeSpec, TaskChecklistTickInput,
    TaskClosure, TaskCommentInput, TaskDoneInput, TaskDueKind, TaskDueSpec, TaskProofMode,
    TaskReassignInput, TaskRecordLink, TaskRecordSummary, TaskRecordType, TaskRepeatFrequency,
    TaskRepeatInput, TaskRuleInput, TaskRuleLine, TaskSource, TaskState, TaskView,
};
use tasks::records::{RecordFuture, RecordReader};
use tasks::tasks::TaskFilter;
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

/// 2026-12-13 12:00 Riyadh (UTC+3).
fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 13, 9, 0, 0).unwrap()
}

/// Shows the record facts to HR only (D3 tests): everyone else gets "no access".
struct HrOnly(Uuid);

impl RecordReader for HrOnly {
    fn summary<'a>(&'a self, caller: Caller<'a>, link: TaskRecordLink) -> RecordFuture<'a> {
        Box::pin(async move {
            if caller.principal.membership_id == self.0 {
                TaskRecordSummary {
                    record_type: link.record_type,
                    id: link.id,
                    access: true,
                    state: Some("ACTIVE".into()),
                    number: None,
                    facts: vec![tasks::model::TaskRecordFact::money(
                        "principal",
                        kernel::Money::from_halalas(500_000),
                    )],
                    brief: None,
                }
            } else {
                TaskRecordSummary::no_access(link)
            }
        })
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    clock: Arc<FakeClock>,
    module: Tasks,
    admin: Principal,
    officer: Principal,
    officer2: Principal,
    manager: Principal,
    staff: Principal,
    staff_employee: Uuid,
    officer_role: Uuid,
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let officer2 =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let manager = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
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
    employee("ADM", admin.membership_id)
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
    let clock = Arc::new(FakeClock::new(noon()));
    let module = Tasks::new(
        db.app_user().clone(),
        clock.clone(),
        Arc::new(HrOnly(admin.membership_id)),
    );
    World {
        db,
        tenant,
        clock,
        module,
        admin,
        officer,
        officer2,
        manager,
        staff,
        staff_employee,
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

fn act() -> TaskActionInput {
    TaskActionInput::default()
}

fn reason(text: &str) -> TaskActionInput {
    TaskActionInput {
        reason: Some(text.into()),
        version: None,
    }
}

fn code_of(error: &AppError) -> String {
    error
        .details
        .first()
        .map(|d| d.code.clone())
        .unwrap_or_default()
}

/// Runs the tasks engine until the queue is empty (outbox dispatch, then the apply jobs).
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
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
        tasks::engine::RECORD_STATE_CHANGED,
        tasks::engine::TASK_CLOSED,
    ] {
        registry
            .subscribe(event, tasks::engine::APPLY_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("tasks-test"),
    )
    .unwrap();
    for _ in 0..30 {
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

/// A loans approval request of `staff` (requested by the manager on his behalf: Rule S).
async fn loan_request(w: &World) -> (Uuid, Uuid) {
    let loan = Uuid::now_v7();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let request: Uuid = sqlx::query_scalar(
        "WITH ty AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en, module) \
                     VALUES ($1, 'loan', 'سلفة', 'Loan', 'loans') RETURNING tenant_id, id) \
         INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
           subject_membership_id, chain_id, chain_version, steps, current_step, assignee_role_code, entity_ref, facts) \
         SELECT tenant_id, id, $2, $3, $4, gen_random_uuid(), 1, '[]', 1, 'hr_admin', $5, '{\"principal\": 500000}' \
         FROM ty RETURNING id",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(w.manager.membership_id)
    .bind(w.staff_employee)
    .bind(w.staff.membership_id)
    .bind(loan)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (request, loan)
}

fn approved(request: Uuid, loan: Uuid) -> DomainEvent {
    DomainEvent::new(
        approvals::REQUEST_APPROVED,
        json!({"request_id": request, "request_type_code": "loan", "module": "loans", "entity_ref": loan, "round": 1}),
    )
}

/// An enabled LOAN_APPROVED rule giving the task to the HR officer pool.
async fn loan_rule(w: &World) -> Uuid {
    let input = TaskRuleInput {
        event_code: "LOAN_APPROVED".into(),
        name_ar: "صرف السلف".into(),
        name_en: "Disburse loans".into(),
        condition: None,
        lines: vec![TaskRuleLine {
            template_id: None,
            title: Some("صرف سلفة {employee}".into()),
            details: None,
            checklist: Vec::new(),
            priority: None,
            assignee: TaskAssigneeSpec {
                kind: TaskAssigneeKind::Role,
                membership_id: None,
                role_id: Some(w.officer_role),
            },
            due: TaskDueSpec {
                kind: TaskDueKind::AfterEvent,
                days: 3,
            },
            blocks_settlement: false,
            termination_reasons: Vec::new(),
            contract_types: Vec::new(),
            after: None,
            condition: None,
            result_fields: Vec::new(),
            result_to: Vec::new(),
        }],
        escalation_role_id: None,
        escalation_days: None,
        reassign_allowed: None,
        enabled: Some(true),
        version: None,
    };
    tasks::rules::create(&w.module, &caller(&w.admin), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn tasks_of(w: &World, who: &Principal, view: TaskView) -> Vec<tasks::model::TaskListItem> {
    let filter = TaskFilter {
        view: Some(view),
        include_closed: true,
        ..TaskFilter::default()
    };
    tasks::tasks::list(
        &w.module,
        &caller(who),
        filter,
        &PageRequest::new(Some(200), None).unwrap(),
    )
    .await
    .unwrap()
    .items
}

async fn notifications(w: &World, kind: &str) -> Vec<(Uuid, serde_json::Value)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(Uuid, serde_json::Value)> = sqlx::query_as(
        "SELECT recipient_membership_id, params FROM notifications WHERE tenant_id = $1 AND kind = $2 ORDER BY created_at",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(kind)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

// --- §13 checks 1–4, 9: the rule engine, Rule P, Rule S, pools, D3 -------------------------------

#[tokio::test]
async fn an_approved_loan_opens_one_record_proven_pool_task_that_closes_only_by_its_record() {
    let w = world().await;
    let rule = loan_rule(&w).await;
    let (request, loan) = loan_request(&w).await;
    // Re-delivered event: still one task (unique rule + source + line).
    publish(&w, approved(request, loan)).await;
    publish(&w, approved(request, loan)).await;
    drain(&w).await;
    let pool = tasks_of(&w, &w.officer, TaskView::Mine).await;
    assert_eq!(pool.len(), 1, "one task for the officer pool");
    let task = &pool[0];
    assert!(task.in_pool);
    assert_eq!(task.source, TaskSource::Loan);
    assert_eq!(task.proof_mode, TaskProofMode::Record);
    assert_eq!(task.proof_state.as_deref(), Some("DISBURSED"));
    assert!(task.number.starts_with("TSK-2026-"));
    // Both officers see it; every pool member was told once.
    assert_eq!(tasks_of(&w, &w.officer2, TaskView::Mine).await.len(), 1);
    assert_eq!(notifications(&w, "TASK_ASSIGNED").await.len(), 2);

    // Rule S: subject = the borrower, requester = the manager, creator = the system + the rule.
    let detail = tasks::tasks::get(&w.module, &caller(&w.officer), task.id)
        .await
        .unwrap();
    assert_eq!(
        detail.subject.as_ref().map(|s| s.id),
        Some(w.staff_employee)
    );
    assert_eq!(
        detail.requester.as_ref().map(|r| r.membership_id),
        Some(w.manager.membership_id)
    );
    assert!(detail.creator.is_none());
    assert_eq!(detail.rule.as_ref().map(|r| r.id), Some(rule));
    assert!(detail.actions.take && !detail.actions.done);
    // D3: an officer without the loan's read sees the task but no record facts.
    let summary = detail.record_summary.unwrap();
    assert!(!summary.access && summary.facts.is_empty() && summary.state.is_none());
    let as_admin = tasks::tasks::get(&w.module, &caller(&w.admin), task.id)
        .await
        .unwrap();
    assert!(as_admin.record_summary.unwrap().access);

    // §13.3: a concurrent take: exactly one wins, the other gets 409 STATE_CHANGED.
    let (one, two, input) = (caller(&w.officer), caller(&w.officer2), act());
    let (first, second) = tokio::join!(
        tasks::actions::take(&w.module, &one, task.id, &input),
        tasks::actions::take(&w.module, &two, task.id, &input),
    );
    let (winner, loser) = match (first, second) {
        (Ok(_), Err(error)) => (w.officer, error),
        (Err(error), Ok(_)) => (w.officer2, error),
        other => panic!("exactly one take must win: {other:?}"),
    };
    assert_eq!(code_of(&loser), "STATE_CHANGED");

    // Rule P: the assignee cannot tick it done.
    let refused = tasks::actions::done(
        &w.module,
        &caller(&winner),
        task.id,
        &TaskDoneInput::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(code_of(&refused), "NEEDS_PROOF");

    // The record reaches the target state → closed PROVEN, timeline «وصل الإثبات».
    publish(
        &w,
        DomainEvent::new(
            tasks::engine::RECORD_STATE_CHANGED,
            json!({"record_type": "LOAN", "record_id": loan, "state": "DISBURSED"}),
        ),
    )
    .await;
    drain(&w).await;
    let done = tasks::tasks::get(&w.module, &caller(&winner), task.id)
        .await
        .unwrap();
    assert_eq!(done.state, TaskState::Done);
    assert_eq!(done.closed_as, Some(TaskClosure::Proven));
    let events = tasks::tasks::events(
        &w.module,
        &caller(&winner),
        task.id,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(
        events
            .items
            .iter()
            .any(|e| e.kind == tasks::model::TaskEventKind::ProofReceived)
    );
    // G5: the take shows the pool role and the person by name, not as ids.
    let taken = events
        .items
        .iter()
        .find(|e| e.kind == tasks::model::TaskEventKind::Taken)
        .expect("a TAKEN event");
    assert_eq!(taken.from_role.as_ref().map(|r| r.id), Some(w.officer_role));
    assert_eq!(
        taken.to_person.as_ref().map(|p| p.membership_id),
        Some(winner.membership_id)
    );
    // A record-proven task never reopens.
    let reopen = tasks::actions::reopen(
        &w.module,
        &caller(&w.admin),
        &meta(),
        task.id,
        &reason("again"),
    )
    .await;
    assert_eq!(code_of(&reopen.unwrap_err()), "NOT_REOPENABLE");
    w.db.drop_database().await;
}

#[tokio::test]
async fn closing_without_proof_needs_the_permission_and_a_reason_and_is_reported() {
    let w = world().await;
    loan_rule(&w).await;
    let (request, loan) = loan_request(&w).await;
    publish(&w, approved(request, loan)).await;
    drain(&w).await;
    let task = tasks_of(&w, &w.officer, TaskView::Mine).await.remove(0);
    // HR officer: no `tasks.task.close_unproven` → 403.
    let refused = tasks::actions::close_unproven(
        &w.module,
        &caller(&w.officer),
        &meta(),
        task.id,
        &reason("ten chars and more"),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    // HR admin: the reason needs 10–500 characters.
    let short = tasks::actions::close_unproven(
        &w.module,
        &caller(&w.admin),
        &meta(),
        task.id,
        &reason("short"),
    )
    .await
    .unwrap_err();
    assert_eq!(short.code, ErrorCode::ValidationFailed);
    let closed = tasks::actions::close_unproven(
        &w.module,
        &caller(&w.admin),
        &meta(),
        task.id,
        &reason("Paid in cash at the branch (synthetic)"),
    )
    .await
    .unwrap();
    assert_eq!(closed.closed_as, Some(TaskClosure::Unproven));
    let report = tasks::report::report(&w.module, &caller(&w.admin), None, None)
        .await
        .unwrap();
    assert_eq!(report.closed_unproven, 1);
    assert_eq!(report.unproven[0].task_id, task.id);
    // The audit row holds codes only, never the reason.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let after: serde_json::Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'tasks.task.close_unproven'",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(!after.to_string().contains("cash"));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_rejected_request_cancels_its_open_automatic_tasks() {
    let w = world().await;
    loan_rule(&w).await;
    let (request, loan) = loan_request(&w).await;
    publish(&w, approved(request, loan)).await;
    drain(&w).await;
    publish(
        &w,
        DomainEvent::new(
            approvals::REQUEST_CANCELLED,
            json!({"request_id": request, "request_type_code": "loan", "module": "loans", "entity_ref": loan, "round": 1}),
        ),
    )
    .await;
    drain(&w).await;
    let task = tasks_of(&w, &w.officer, TaskView::Mine).await.remove(0);
    assert_eq!(task.state, TaskState::Cancelled);
    assert_eq!(task.closed_as, Some(TaskClosure::SourceCancelled));
    w.db.drop_database().await;
}

// --- D6, checklist, reopen window ---------------------------------------------------------------

fn manual(title: &str, assignee: Uuid) -> NewTaskInput {
    NewTaskInput {
        title: title.into(),
        assignee_membership_id: Some(assignee),
        ..NewTaskInput::default()
    }
}

#[tokio::test]
async fn an_employee_assigns_only_to_himself_and_his_direct_manager() {
    let w = world().await;
    let staff = caller(&w.staff);
    tasks::tasks::create(
        &w.module,
        &staff,
        &manual("Prepare my report", w.staff.membership_id),
    )
    .await
    .unwrap();
    let to_manager = tasks::tasks::create(
        &w.module,
        &staff,
        &manual("Review my report", w.manager.membership_id),
    )
    .await
    .unwrap();
    assert_eq!(
        to_manager.creator.unwrap().membership_id,
        w.staff.membership_id
    );
    let refused = tasks::tasks::create(
        &w.module,
        &staff,
        &manual("Do my report", w.admin.membership_id),
    )
    .await
    .unwrap_err();
    assert_eq!(code_of(&refused), "OUT_OF_REACH");
    let pool = NewTaskInput {
        title: "Pool task".into(),
        pool_role_id: Some(w.officer_role),
        ..NewTaskInput::default()
    };
    assert_eq!(
        code_of(
            &tasks::tasks::create(&w.module, &staff, &pool)
                .await
                .unwrap_err()
        ),
        "OUT_OF_REACH"
    );
    // The manager assigns to his team; HR (create_any) to anyone and to pools.
    tasks::tasks::create(
        &w.module,
        &caller(&w.manager),
        &manual("Team task", w.staff.membership_id),
    )
    .await
    .unwrap();
    tasks::tasks::create(&w.module, &caller(&w.admin), &pool)
        .await
        .unwrap();
    // A past due date is refused.
    let past = NewTaskInput {
        due_on: CivilDate::from_ymd(2026, 12, 12),
        ..manual("Late task", w.staff.membership_id)
    };
    assert_eq!(
        code_of(
            &tasks::tasks::create(&w.module, &staff, &past)
                .await
                .unwrap_err()
        ),
        "IN_THE_PAST"
    );
    // GIVEN shows the manual tasks I created; someone else's task is a 404 to me.
    assert_eq!(tasks_of(&w, &w.staff, TaskView::Given).await.len(), 2);
    // G1: the picker offers exactly whom D6 allows — the employee: himself + his manager, no pools.
    let options = tasks::tasks::assignees(&w.module, &staff, None)
        .await
        .unwrap();
    let mut people: Vec<Uuid> = options.people.iter().map(|p| p.membership_id).collect();
    people.sort();
    let mut expected = vec![w.staff.membership_id, w.manager.membership_id];
    expected.sort();
    assert_eq!(people, expected);
    assert!(options.roles.is_empty());
    // HR (create_any, company-wide) sees the employees with users and the role pools.
    let hr = tasks::tasks::assignees(&w.module, &caller(&w.admin), None)
        .await
        .unwrap();
    assert!(
        hr.people
            .iter()
            .any(|p| p.membership_id == w.staff.membership_id)
    );
    assert!(hr.roles.iter().any(|r| r.id == w.officer_role));
    // G9: the list searches the employee concerned by name, within the rows the caller sees.
    let filter = TaskFilter {
        view: Some(TaskView::Given),
        q: Some("STAFF".into()),
        ..TaskFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    assert!(
        tasks::tasks::list(&w.module, &caller(&w.manager), filter, &page)
            .await
            .unwrap()
            .items
            .is_empty(),
        "the manager's own task has no subject called STAFF"
    );
    let stranger = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let hidden = tasks::tasks::get(&w.module, &caller(&stranger), to_manager.id)
        .await
        .unwrap_err();
    assert_eq!(hidden.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_checklist_task_closes_on_the_last_tick_and_reopens_within_30_days() {
    let w = world().await;
    let input = NewTaskInput {
        checklist: vec!["First".into(), "Second".into()],
        checklist_closes: true,
        ..manual("Onboarding desk", w.staff.membership_id)
    };
    let task = tasks::tasks::create(&w.module, &caller(&w.manager), &input)
        .await
        .unwrap();
    assert_eq!(task.proof_mode, TaskProofMode::Checklist);
    let staff = caller(&w.staff);
    assert_eq!(
        code_of(
            &tasks::actions::done(&w.module, &staff, task.id, &TaskDoneInput::default())
                .await
                .unwrap_err()
        ),
        "NEEDS_CHECKLIST"
    );
    let tick = TaskChecklistTickInput { done: true };
    let after_first =
        tasks::checklist::tick(&w.module, &staff, task.id, task.checklist[0].id, &tick)
            .await
            .unwrap();
    assert_eq!(after_first.state, TaskState::Open);
    let after_last =
        tasks::checklist::tick(&w.module, &staff, task.id, task.checklist[1].id, &tick)
            .await
            .unwrap();
    assert_eq!(after_last.state, TaskState::Done);
    assert_eq!(after_last.closed_as, Some(TaskClosure::Checklist));
    // The creator (manager) was told.
    assert_eq!(
        notifications(&w, "TASK_DONE").await[0].0,
        w.manager.membership_id
    );
    // Reopen within 30 days works; after 30 days it is refused.
    tasks::actions::reopen(
        &w.module,
        &caller(&w.manager),
        &meta(),
        task.id,
        &reason("One more step"),
    )
    .await
    .unwrap();
    tasks::checklist::tick(
        &w.module,
        &staff,
        task.id,
        task.checklist[1].id,
        &TaskChecklistTickInput { done: false },
    )
    .await
    .unwrap();
    let closed = tasks::checklist::tick(&w.module, &staff, task.id, task.checklist[1].id, &tick)
        .await
        .unwrap();
    assert_eq!(closed.state, TaskState::Done);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE tasks SET closed_at = closed_at - interval '31 days', version = version + 1 WHERE tenant_id = $1 AND id = $2")
        .bind(*w.tenant.tenant_id.as_uuid())
        .bind(task.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let late = tasks::actions::reopen(
        &w.module,
        &caller(&w.manager),
        &meta(),
        task.id,
        &reason("Too late"),
    )
    .await;
    assert_eq!(code_of(&late.unwrap_err()), "NOT_REOPENABLE");
    w.db.drop_database().await;
}

// --- §13.6 overdue / escalation / reminder limit, fixed clock -----------------------------------

async fn run_daily(w: &World, at: DateTime<Utc>) -> tasks::daily::Ran {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let ran = tasks::daily::run(&mut tx, at).await.unwrap();
    tx.commit().await.unwrap();
    ran
}

#[tokio::test]
async fn overdue_notices_on_day_one_and_four_escalate_on_day_three_and_reminders_are_limited() {
    let w = world().await;
    let input = NewTaskInput {
        due_on: CivilDate::from_ymd(2026, 12, 13),
        ..manual("Due today", w.staff.membership_id)
    };
    let task = tasks::tasks::create(&w.module, &caller(&w.manager), &input)
        .await
        .unwrap();
    // 08:00 Riyadh on the due day: not yet "due today" (09:00); 10:00: due today, once.
    assert_eq!(
        run_daily(&w, Utc.with_ymd_and_hms(2026, 12, 13, 5, 0, 0).unwrap())
            .await
            .due_today,
        0
    );
    assert_eq!(
        run_daily(&w, Utc.with_ymd_and_hms(2026, 12, 13, 7, 0, 0).unwrap())
            .await
            .due_today,
        1
    );
    assert_eq!(
        run_daily(&w, Utc.with_ymd_and_hms(2026, 12, 13, 8, 0, 0).unwrap())
            .await
            .due_today,
        0
    );
    let day = |d: u32| Utc.with_ymd_and_hms(2026, 12, d, 9, 15, 0).unwrap();
    assert_eq!(run_daily(&w, day(14)).await.overdue, 1, "day 1");
    assert_eq!(
        run_daily(&w, day(14)).await.overdue,
        0,
        "re-run adds nothing"
    );
    assert_eq!(run_daily(&w, day(15)).await.overdue, 0, "day 2");
    let day3 = run_daily(&w, day(16)).await;
    assert_eq!(
        (day3.overdue, day3.escalated),
        (0, 1),
        "day 3: escalation to the creator"
    );
    assert_eq!(run_daily(&w, day(17)).await.overdue, 1, "day 4");
    let escalated = notifications(&w, "TASK_ESCALATED").await;
    assert_eq!(escalated.len(), 1);
    assert_eq!(escalated[0].0, w.manager.membership_id);
    // Notices carry the number only.
    assert_eq!(escalated[0].1["task_number"], json!(task.number));
    // The list line: overdue days in the company's calendar.
    w.clock.set(day(14));
    assert_eq!(
        tasks_of(&w, &w.staff, TaskView::Mine).await[0].overdue_days,
        Some(1)
    );
    // «تذكير»: once per 24 h.
    tasks::actions::remind(&w.module, &caller(&w.manager), task.id, &act())
        .await
        .unwrap();
    let again = tasks::actions::remind(&w.module, &caller(&w.manager), task.id, &act())
        .await
        .unwrap_err();
    assert_eq!(code_of(&again), "REMINDED_RECENTLY");
    w.clock.advance(TimeDelta::hours(25));
    tasks::actions::remind(&w.module, &caller(&w.manager), task.id, &act())
        .await
        .unwrap();
    w.db.drop_database().await;
}

// --- comments, series ---------------------------------------------------------------------------

#[tokio::test]
async fn comment_text_never_reaches_a_notification_and_only_readers_hear_of_a_mention() {
    let w = world().await;
    let task = tasks::tasks::create(
        &w.module,
        &caller(&w.manager),
        &manual("Talk it over", w.staff.membership_id),
    )
    .await
    .unwrap();
    let body = "Synthetic private remark 7f3a";
    let comment = tasks::comments::add(
        &w.module,
        &caller(&w.staff),
        task.id,
        &TaskCommentInput {
            body: body.into(),
            mentions: vec![w.manager.membership_id, w.officer.membership_id],
        },
    )
    .await
    .unwrap();
    let mentions = notifications(&w, "TASK_MENTION").await;
    // The manager (creator) reads the task; the officer's read covers the subject too (HR ALL).
    assert!(
        mentions
            .iter()
            .any(|(who, _)| *who == w.manager.membership_id)
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND params::text LIKE '%7f3a%'",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(leaked, 0);
    // The author deletes it: the text is erased.
    tasks::comments::delete(&w.module, &caller(&w.staff), task.id, comment.id)
        .await
        .unwrap();
    let page = tasks::comments::list(
        &w.module,
        &caller(&w.manager),
        task.id,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(page.items[0].deleted && page.items[0].body.is_none());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_monthly_series_creates_the_next_occurrence_lead_days_early_and_stops() {
    let w = world().await;
    let input = NewTaskInput {
        due_on: CivilDate::from_ymd(2027, 1, 1),
        repeat: Some(TaskRepeatInput {
            frequency: TaskRepeatFrequency::Monthly,
            interval_days: None,
            weekdays: Vec::new(),
            month_day: Some(1),
            ends: None,
            ends_after: None,
            ends_on: None,
        }),
        ..manual("Monthly check", w.staff.membership_id)
    };
    let first = tasks::tasks::create(&w.module, &caller(&w.staff), &input)
        .await
        .unwrap();
    let series = first.series_id.unwrap();
    // 1 Feb is created on 29 Jan (lead 3 days), not before.
    assert_eq!(
        run_daily(&w, Utc.with_ymd_and_hms(2027, 1, 28, 9, 0, 0).unwrap())
            .await
            .occurrences,
        0
    );
    assert_eq!(
        run_daily(&w, Utc.with_ymd_and_hms(2027, 1, 29, 9, 0, 0).unwrap())
            .await
            .occurrences,
        1
    );
    assert_eq!(
        run_daily(&w, Utc.with_ymd_and_hms(2027, 1, 29, 10, 0, 0).unwrap())
            .await
            .occurrences,
        0
    );
    // The first occurrence stays open (D7); the series stops for the future only.
    let stopped = tasks::series::stop(&w.module, &caller(&w.staff), series)
        .await
        .unwrap();
    assert!(stopped.stopped_at.is_some());
    // G3: the task page carries the repeat rule.
    let shown = tasks::tasks::get(&w.module, &caller(&w.staff), first.id)
        .await
        .unwrap();
    let rule = shown.series.expect("series rule on the task");
    assert_eq!(rule.frequency, TaskRepeatFrequency::Monthly);
    assert_eq!(rule.month_day, Some(1));
    assert!(rule.stopped_at.is_some());
    assert_eq!(
        run_daily(&w, Utc.with_ymd_and_hms(2027, 2, 27, 9, 0, 0).unwrap())
            .await
            .occurrences,
        0
    );
    let mine = tasks_of(&w, &w.staff, TaskView::Mine).await;
    assert_eq!(
        mine.iter().filter(|t| t.series_id == Some(series)).count(),
        2
    );
    // Someone else cannot stop it (404).
    let other = tasks::series::stop(&w.module, &caller(&w.manager), series)
        .await
        .unwrap_err();
    assert_eq!(other.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_member_without_a_role_is_refused_everywhere() {
    let w = world().await;
    let nobody = member(w.db.migrator(), w.db.app_user(), w.tenant, &[]).await;
    let filter = TaskFilter::default();
    let page = PageRequest::new(None, None).unwrap();
    let error = tasks::tasks::list(&w.module, &caller(&nobody), filter, &page)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = tasks::tasks::summary(&w.module, &caller(&nobody))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = tasks::tasks::get(&w.module, &caller(&nobody), Uuid::now_v7())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let _ = TaskRecordType::Loan;
    w.db.drop_database().await;
}

/// T-0210: the tasks of one person's first page. Without the right on him it is a refusal, never an
/// empty list that reads as "nothing waits".
#[tokio::test]
async fn the_open_tasks_about_a_person_need_the_right_on_him() {
    let w = world().await;
    tasks::tasks::create(
        &w.module,
        &caller(&w.admin),
        &NewTaskInput {
            subject_employee_id: Some(w.staff_employee),
            ..manual("Synthetic follow-up", w.officer.membership_id)
        },
    )
    .await
    .unwrap();
    let page = PageRequest::new(Some(20), None).unwrap();
    let found = tasks::tasks::open_about(&w.module, &caller(&w.admin), w.staff_employee, &page)
        .await
        .unwrap();
    assert_eq!(found.items.len(), 1);
    assert_eq!(found.items[0].title, "Synthetic follow-up");
    let refused = tasks::tasks::open_about(&w.module, &caller(&w.staff), w.staff_employee, &page)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// T-0150: a locked payroll run opens the task to pay it, also in a company that never saw its rules; the
/// state PAID closes it. A month that opens again gets a new task about the one employee.
#[tokio::test]
async fn a_locked_payroll_run_is_a_task_until_it_is_paid() {
    let w = world().await;
    let run = Uuid::now_v7();
    let state = |state: &str, again: Option<Uuid>, employee: Option<Uuid>| {
        DomainEvent::new(
            tasks::engine::RECORD_STATE_CHANGED,
            json!({"record_type": "PAYROLL_RUN", "record_id": run, "state": state,
                "legal_entity_id": Uuid::now_v7(), "source_ref": again, "employee_id": employee}),
        )
    };
    // Delivered twice: one task.
    publish(&w, state("LOCKED", None, None)).await;
    publish(&w, state("LOCKED", None, None)).await;
    drain(&w).await;
    let open = tasks_of(&w, &w.admin, TaskView::Mine).await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].source, TaskSource::Payroll);
    assert_eq!(open[0].proof_mode, TaskProofMode::Record);
    assert_eq!(open[0].proof_state.as_deref(), Some("PAID"));
    publish(&w, state("PAID", None, None)).await;
    drain(&w).await;
    let detail = tasks::tasks::get(&w.module, &caller(&w.admin), open[0].id)
        .await
        .unwrap();
    assert_eq!(detail.closed_as, Some(TaskClosure::Proven));

    publish(
        &w,
        state("LOCKED", Some(Uuid::now_v7()), Some(w.staff_employee)),
    )
    .await;
    drain(&w).await;
    let again: Vec<_> = tasks_of(&w, &w.admin, TaskView::Mine)
        .await
        .into_iter()
        .filter(|task| task.state != TaskState::Done)
        .collect();
    assert_eq!(again.len(), 1);
    let detail = tasks::tasks::get(&w.module, &caller(&w.admin), again[0].id)
        .await
        .unwrap();
    assert_eq!(detail.subject.map(|s| s.id), Some(w.staff_employee));
}

/// T-0327: a violation the employee was not told of is a task of HR, also in a company that never saw its rules. TOLD closes it,
/// a decision before that cancels it, and it never goes to the person himself.
#[tokio::test]
async fn hr_gets_a_task_to_tell_the_employee_of_his_violation() {
    let w = world().await;
    let say = |violation: Uuid, state: &str, employee: Uuid| {
        DomainEvent::new(
            tasks::engine::RECORD_STATE_CHANGED,
            json!({"record_type": "VIOLATION", "record_id": violation, "state": state,
                "cancelled": state == "NOT_TO_TELL", "employee_id": employee, "legal_entity_id": null}),
        )
    };
    let of_staff = async || untold_violation(&w, w.staff_employee, w.staff.membership_id).await;
    let (told, decided, late) = (of_staff().await, of_staff().await, of_staff().await);
    // He was told before the event was handled, or there is no such violation: nothing would close a task.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE discipline_violations SET told_at = now(), told_by_membership_id = $2, statement_due_on = DATE '2026-12-07' \
         WHERE id = $1",
    )
    .bind(late)
    .bind(w.officer.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for gone in [late, Uuid::now_v7()] {
        publish(&w, say(gone, "TO_TELL", w.staff_employee)).await;
    }
    drain(&w).await;
    assert!(tasks_of(&w, &w.officer, TaskView::Mine).await.is_empty());

    publish(&w, say(told, "TO_TELL", w.staff_employee)).await;
    publish(&w, say(told, "TO_TELL", w.staff_employee)).await;
    drain(&w).await;
    let open = tasks_of(&w, &w.officer, TaskView::Mine).await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].source, TaskSource::Violation);
    assert_eq!(open[0].proof_state.as_deref(), Some("TOLD"));
    assert!(tasks_of(&w, &w.staff, TaskView::Mine).await.is_empty());
    publish(&w, say(told, "TOLD", w.staff_employee)).await;
    drain(&w).await;
    let closed = tasks::tasks::get(&w.module, &caller(&w.officer), open[0].id)
        .await
        .unwrap();
    assert_eq!(closed.closed_as, Some(TaskClosure::Proven));

    publish(&w, say(decided, "TO_TELL", w.staff_employee)).await;
    drain(&w).await;
    publish(&w, say(decided, "NOT_TO_TELL", w.staff_employee)).await;
    drain(&w).await;
    let states: Vec<_> = tasks_of(&w, &w.officer, TaskView::Mine)
        .await
        .into_iter()
        .filter(|task| task.id != open[0].id)
        .map(|task| task.state)
        .collect();
    assert_eq!(states, [TaskState::Cancelled]);

    // An officer with a violation: his colleague gets the task, and he hears and finds nothing of it until he was told.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let himself: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
         nationality, gender, hire_date, legal_entity_id, membership_id) \
         SELECT tenant_id, 'OFF', 'موظف', 'تجريبي', 'Synthetic', 'Officer', 'SAU', 'MALE', DATE '2020-01-01', \
           legal_entity_id, $2 FROM employees WHERE id = $1 RETURNING id",
    )
    .bind(w.staff_employee)
    .bind(w.officer.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let his = untold_violation(&w, himself, w.officer.membership_id).await;
    let notices = async || {
        notifications(&w, "TASK_ASSIGNED")
            .await
            .iter()
            .filter(|(to, _)| *to == w.officer.membership_id)
            .count()
    };
    let (heard, open) = (
        notices().await,
        tasks::tasks::summary(&w.module, &caller(&w.officer))
            .await
            .unwrap()
            .mine_open,
    );
    publish(&w, say(his, "TO_TELL", himself)).await;
    drain(&w).await;
    let task = tasks_of(&w, &w.officer2, TaskView::Mine)
        .await
        .into_iter()
        .find(|task| task.state == TaskState::Open)
        .unwrap();
    assert_eq!(notices().await, heard);
    for view in [TaskView::Mine, TaskView::All] {
        assert!(
            tasks_of(&w, &w.officer, view)
                .await
                .iter()
                .all(|one| one.id != task.id)
        );
    }
    let summary = tasks::tasks::summary(&w.module, &caller(&w.officer))
        .await
        .unwrap();
    assert_eq!(summary.mine_open, open);
    let found = tasks::tasks::get(&w.module, &caller(&w.officer), task.id).await;
    assert_eq!(found.unwrap_err().code, ErrorCode::NotFound);
    // Nor does a figure tell him of it.
    // The database writes the real day of a new task, not that of the test clock.
    let around = |days: i64| {
        let day = (Utc::now() + TimeDelta::days(days)).date_naive();
        Some(kernel::CivilDate::from_naive(day))
    };
    let created = async |who: &Principal| {
        tasks::report::report(&w.module, &caller(who), around(-1), around(1))
            .await
            .unwrap()
            .created
    };
    let (all, without) = (created(&w.officer2).await, created(&w.officer).await);
    assert_eq!(all, without + 1);
    // Nobody gives it to him, nor to a role that only he holds.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope) VALUES ($1, $2, 'owner', 'ALL')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.officer.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    let owners = access::roles::find_role(&mut tx, "owner")
        .await
        .unwrap()
        .unwrap()
        .id;
    tx.commit().await.unwrap();
    for (person, role) in [(Some(w.officer.membership_id), None), (None, Some(owners))] {
        let input = TaskReassignInput {
            assignee_membership_id: person,
            pool_role_id: role,
            reason: None,
            version: None,
        };
        let refused =
            tasks::actions::reassign(&w.module, &caller(&w.admin), &meta(), task.id, &input)
                .await
                .unwrap_err();
        assert_eq!(refused.details[0].code, "OUT_OF_REACH");
    }

    // Told, he may find what was done about it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let request: Uuid =
        sqlx::query_scalar("SELECT approval_request_id FROM discipline_violations WHERE id = $1")
            .bind(his)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    approvals::requests::subject_was_told(&mut tx, request)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    tasks::tasks::get(&w.module, &caller(&w.officer), task.id)
        .await
        .unwrap();
}

/// A violation of `employee`, whose user is `member`, that HR has still to tell him of, with its request.
async fn untold_violation(w: &World, employee: Uuid, member: Uuid) -> Uuid {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let violation: Uuid = sqlx::query_scalar(
        "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, prior_count, \
         occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes, warnings, statement_due_on, tell_by_task) \
         VALUES ($1, $2, 'late_15', DATE '2026-12-01', DATE '2026-12-01', 0, 1, 'WRITTEN_WARNING', 0, 0, '', '{}', \
           DATE '2026-12-06', true) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let request: Uuid = sqlx::query_scalar(
        "WITH kind AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en, module) \
             VALUES ($1, 'discipline_penalty', 'جزاء', 'Penalty', 'discipline') \
             ON CONFLICT (tenant_id, code) DO UPDATE SET name_ar = EXCLUDED.name_ar RETURNING id), \
           chain AS (INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps, active) \
             SELECT $1, id, 'Synthetic', 0, '[{}]', false FROM kind RETURNING id, request_type_id) \
         INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, subject_membership_id, \
           entity_ref, facts, chain_id, chain_version, steps, current_step, assignee_role_code, subject_untold) \
         SELECT $1, request_type_id, $2, $3, $4, $5, '{}', id, 1, '[{}]', 1, 'hr_admin', true FROM chain RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.officer2.membership_id)
    .bind(employee)
    .bind(member)
    .bind(violation)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE discipline_violations SET approval_request_id = $2 WHERE id = $1")
        .bind(violation)
        .bind(request)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    violation
}

/// T-0327: nobody but himself in the role that gets the task: the owner gets it. Nobody but himself there either: the violation says so.
#[tokio::test]
async fn somebody_else_than_himself_is_to_tell_him() {
    let w = world().await;
    let suspend = async |who: &[&Principal]| {
        for one in who {
            access::testing::set_membership_status(w.db.app_user(), one, "suspended").await;
        }
    };
    let to_tell = |violation: Uuid| {
        DomainEvent::new(
            tasks::engine::RECORD_STATE_CHANGED,
            json!({"record_type": "VIOLATION", "record_id": violation, "state": "TO_TELL",
                "cancelled": false, "employee_id": w.staff_employee, "legal_entity_id": null}),
        )
    };
    let nobody = async |violation: Uuid| -> bool {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query_scalar("SELECT nobody_to_tell FROM discipline_violations WHERE id = $1")
            .bind(violation)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    let pool = async |violation: Uuid| -> Option<String> {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query_scalar(
            "SELECT r.code FROM tasks t JOIN roles r ON r.tenant_id = t.tenant_id AND r.id = t.pool_role_id \
             WHERE t.record_id = $1",
        )
        .bind(violation)
        .fetch_optional(&mut *tx)
        .await
        .unwrap()
    };
    // He alone holds the role of the rule.
    suspend(&[&w.admin, &w.officer, &w.officer2]).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope) VALUES ($1, $2, 'hr_officer', 'ALL')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let first = untold_violation(&w, w.staff_employee, w.staff.membership_id).await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let owner = member_with_role(migrator, app, w.tenant, DefaultRole::Owner).await;
    publish(&w, to_tell(first)).await;
    drain(&w).await;
    assert_eq!(pool(first).await.as_deref(), Some("owner"));
    assert!(!nobody(first).await);
    assert!(
        tasks_of(&w, &owner, TaskView::Mine)
            .await
            .iter()
            .any(|task| task.source == TaskSource::Violation)
    );

    suspend(&[&owner]).await;
    let second = untold_violation(&w, w.staff_employee, w.staff.membership_id).await;
    publish(&w, to_tell(second)).await;
    drain(&w).await;
    assert_eq!(pool(second).await, None);
    assert!(nobody(second).await);
}
