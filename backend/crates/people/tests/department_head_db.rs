//! T-0171: the head of an org unit and the approval step «department head», through the real
//! approvals engine and the real people directory on PostgreSQL (TestDb, RLS). Synthetic data only.
//! T-0236 slice 3: the steps «main department head» and «branch manager» (head of a work location);
//! G7a: the managers of an area, a business unit and an employee group.
//!
//! Org tree: company ← operations ← warehouse. The worker is in the warehouse.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::Approvals;
use approvals::chain::{IfNoActor, OnTimeout, StepActor, StepSpec};
use approvals::config::{ChainInput, RequestTypeInput, SubmitMode};
use approvals::requests::{
    self, ApprovalRequest, Decision, DecisionInput, HistoryEntry, HistoryEvent, RequestStatus,
    SubmitInput,
};
use audit::RequestMeta;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, SystemClock, TenantContext};
use people::Ctx;
use people::directory::PeopleDirectory;
use people::heads::{self, OrgUnitHeadInput, OrgUnitHeadIssue};
use people::org_units::{self, OrgUnit, OrgUnitInput};
use people::work_locations::{
    self, WorkLocation, WorkLocationHeadInput, WorkLocationInput, WorkLocationStatus,
};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
]);
static ACCESS: RoleAccess = RoleAccess;

/// An employee with his own user.
#[derive(Clone, Copy)]
struct Person {
    employee: Uuid,
    user: Principal,
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    legal_entity: Uuid,
    hr: Principal,
    owner: Principal,
    company: Uuid,
    operations: Uuid,
    warehouse: Uuid,
    worker: Person,
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let owner =
            member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
        let legal_entity = insert_legal_entity(&db, tenant).await;
        let company = insert_unit(&db, tenant, "Company", None).await;
        let operations = insert_unit(&db, tenant, "Operations", Some(company)).await;
        let warehouse = insert_unit(&db, tenant, "Warehouse", Some(operations)).await;
        let worker = insert_person(&db, tenant, legal_entity, "WORKER", Some(warehouse)).await;
        World {
            db,
            tenant,
            legal_entity,
            hr,
            owner,
            company,
            operations,
            warehouse,
            worker,
        }
    }

    async fn person(&self, code: &str, unit: Option<Uuid>) -> Person {
        insert_person(&self.db, self.tenant, self.legal_entity, code, unit).await
    }

    fn engine(&self) -> Approvals {
        Approvals::new(
            self.db.app_user().clone(),
            Arc::new(PeopleDirectory),
            Arc::new(SystemClock),
        )
    }

    async fn set_head(
        &self,
        unit: Uuid,
        employee_id: Option<Uuid>,
        since: Option<CivilDate>,
    ) -> Result<OrgUnit, AppError> {
        let caller = caller(self.hr);
        heads::set(
            &ctx(&self.db, &caller),
            &RequestMeta::default(),
            unit,
            &OrgUnitHeadInput { employee_id, since },
        )
        .await
    }

    /// (unit, issue, covered by), sorted by unit.
    async fn without_head(&self) -> Vec<(Uuid, OrgUnitHeadIssue, Option<Uuid>)> {
        let caller = caller(self.hr);
        heads::without_head(&ctx(&self.db, &caller))
            .await
            .unwrap()
            .items
            .into_iter()
            .map(|unit| (unit.org_unit_id, unit.issue, unit.covered_by_org_unit_id))
            .collect()
    }

    /// A request type with one path of these steps.
    async fn request_type(&self, code: &str, steps: Vec<StepSpec>) {
        let engine = self.engine();
        let caller = caller(self.hr);
        let created = approvals::config::create_type(
            &engine,
            &caller,
            &RequestMeta::default(),
            &RequestTypeInput {
                code: Some(code.into()),
                name_ar: "طلب تجريبي".into(),
                name_en: "Synthetic request".into(),
                module: Some("leave".into()),
                enabled: Some(true),
                submit_mode: Some(SubmitMode::Both),
                ..RequestTypeInput::default()
            },
        )
        .await
        .unwrap();
        approvals::config::create_chain(
            &engine,
            &caller,
            &RequestMeta::default(),
            created.id,
            &ChainInput {
                after_actions: None,
                name: "Only path".into(),
                priority: 0,
                condition: None,
                steps,
                active: true,
            },
        )
        .await
        .unwrap();
    }

    /// As the owning module does it (in its own transaction), then as the requester reads it.
    async fn submit(&self, by: Principal, code: &str, about: Option<Uuid>) -> ApprovalRequest {
        let mut tx = self.db.app_user().begin_tenant(&by.tenant).await.unwrap();
        let sent = requests::submit_in(
            &self.engine(),
            &mut tx,
            &caller(by),
            &RequestMeta::default(),
            &SubmitInput {
                request_type_code: code.into(),
                subject_ref: about,
                entity_ref: None,
                facts: None,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        requests::get(&self.engine(), &caller(by), sent.id)
            .await
            .unwrap()
            .request
    }

    async fn approve(
        &self,
        by: Principal,
        request: &ApprovalRequest,
    ) -> Result<ApprovalRequest, AppError> {
        requests::decide(
            &self.engine(),
            &caller(by),
            &RequestMeta::default(),
            request.id,
            &DecisionInput {
                decision: Decision::Approve,
                activation: request.activation,
                comment: None,
            },
        )
        .await
    }

    /// The history rows the system wrote: (step, event, reason).
    async fn system_lines(&self, request: Uuid) -> Vec<(Option<i32>, HistoryEvent, String)> {
        let history: Vec<HistoryEntry> = requests::get(&self.engine(), &caller(self.hr), request)
            .await
            .unwrap()
            .history;
        history
            .into_iter()
            .filter(|row| row.actor_membership_id.is_none())
            .map(|row| (row.step, row.event, row.reason.unwrap_or_default()))
            .collect()
    }

    /// One statement as the runtime role inside the tenant.
    async fn set_parent(&self, unit: Uuid, parent: Option<Uuid>) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query("UPDATE org_units SET parent_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(unit)
            .bind(parent)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// What recording a leaving date does: INACTIVE at once, the end date still ahead.
    async fn on_notice(&self, employee: Uuid) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query(
            "UPDATE employees SET status = 'INACTIVE', end_date = CURRENT_DATE + 30 \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(employee)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &ACCESS,
    }
}

fn ctx<'a>(db: &'a TestDb, caller: &'a Caller<'a>) -> Ctx<'a> {
    Ctx {
        database: db.app_user(),
        keyring: None,
        caller,
    }
}

async fn insert_legal_entity(db: &TestDb, tenant: TenantContext) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn insert_unit(db: &TestDb, tenant: TenantContext, name: &str, parent: Option<Uuid>) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($1, 'وحدة', $2, $3) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(name)
    .bind(parent)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// An employee (hired 2020-01-01) without a user.
async fn insert_employee(
    db: &TestDb,
    tenant: TenantContext,
    legal_entity: Uuid,
    code: &str,
    unit: Option<Uuid>,
) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(legal_entity)
    .bind(unit)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn insert_person(
    db: &TestDb,
    tenant: TenantContext,
    legal_entity: Uuid,
    code: &str,
    unit: Option<Uuid>,
) -> Person {
    let employee = insert_employee(db, tenant, legal_entity, code, unit).await;
    let user = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Employee).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, employee, user.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    Person { employee, user }
}

fn head_step(if_no_actor: Option<IfNoActor>) -> StepSpec {
    StepSpec {
        actor: StepActor::DepartmentHead,
        membership_id: None,
        role_code: None,
        manager_level: None,
        sla_days: 0,
        on_timeout: OnTimeout::Escalate,
        if_no_actor,
        reassign_to_membership_id: None,
    }
}

fn role_step(code: &str) -> StepSpec {
    StepSpec {
        actor: StepActor::Role,
        role_code: Some(code.into()),
        ..head_step(None)
    }
}

fn code_of(error: &AppError) -> (&str, &str) {
    (
        error.details[0].field.as_str(),
        error.details[0].code.as_str(),
    )
}

#[tokio::test]
async fn the_head_decides_and_his_own_request_goes_to_the_head_above() {
    let w = World::new().await;
    let head = w.person("HEAD", Some(w.warehouse)).await;
    let boss = w.person("BOSS", Some(w.company)).await;
    w.set_head(w.warehouse, Some(head.employee), None)
        .await
        .unwrap();
    // Operations, between the two, has no head: it is passed on the way up.
    w.set_head(w.company, Some(boss.employee), None)
        .await
        .unwrap();
    w.request_type("general", vec![head_step(None), role_step("hr_admin")])
        .await;

    // Head found: the request waits for him by name, and he decides it.
    let request = w.submit(w.worker.user, "general", None).await;
    assert_eq!(
        request.assignee_membership_id,
        Some(head.user.membership_id)
    );
    assert_eq!(request.assignee.as_ref().unwrap().id, head.employee);
    assert!(w.system_lines(request.id).await.is_empty());
    let refused = w.approve(w.worker.user, &request).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let next = w.approve(head.user, &request).await.unwrap();
    assert_eq!(next.current_step, Some(2));

    // The head is the requester: the nearest head above him, never himself.
    let own = w.submit(head.user, "general", None).await;
    assert_eq!(own.assignee_membership_id, Some(boss.user.membership_id));
    let refused = w.approve(head.user, &own).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    // The same when HR submits it about him.
    let about = w.submit(w.hr, "general", Some(head.employee)).await;
    assert_eq!(about.assignee_membership_id, Some(boss.user.membership_id));

    // The top head's own request: nobody above, so the HR admin, and the history says why.
    let top = w.submit(boss.user, "general", None).await;
    assert_eq!(top.assignee_membership_id, None);
    assert_eq!(top.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_eq!(
        w.system_lines(top.id).await,
        [(
            Some(1),
            HistoryEvent::Escalate,
            "no_department_head".to_owned()
        )]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn with_no_head_up_the_tree_the_step_rule_applies_and_a_skip_is_always_visible() {
    let w = World::new().await;
    let no_unit = w.person("NOUNIT", None).await;
    let skip = || head_step(Some(IfNoActor::Skip));
    w.request_type("fallback", vec![head_step(None), role_step("owner")])
        .await;
    w.request_type("skip", vec![skip(), role_step("hr_admin")])
        .await;
    w.request_type(
        "middle",
        vec![role_step("hr_admin"), skip(), role_step("owner")],
    )
    .await;
    w.request_type("last", vec![skip()]).await;
    let line = |step, event| (Some(step), event, "no_department_head".to_owned());

    // An employee without a unit is the same as no head.
    for requester in [w.worker, no_unit] {
        let request = w.submit(requester.user, "fallback", None).await;
        assert_eq!(request.current_step, Some(1));
        assert_eq!(request.assignee_role_code.as_deref(), Some("hr_admin"));
        assert_eq!(
            w.system_lines(request.id).await,
            [line(1, HistoryEvent::Escalate)]
        );

        let request = w.submit(requester.user, "skip", None).await;
        assert_eq!(request.current_step, Some(2));
        assert_eq!(
            w.system_lines(request.id).await,
            [line(1, HistoryEvent::Skip)]
        );
    }

    // Passed over in the middle, after a decision.
    let request = w.submit(w.worker.user, "middle", None).await;
    let next = w.approve(w.hr, &request).await.unwrap();
    assert_eq!(next.current_step, Some(3));
    assert_eq!(
        w.system_lines(request.id).await,
        [line(2, HistoryEvent::Skip)]
    );
    let done = w.approve(w.owner, &next).await.unwrap();
    assert_eq!(done.status, RequestStatus::Approved);

    // The only step is never passed over: a request does not end without a decider.
    let request = w.submit(w.worker.user, "last", None).await;
    assert_eq!(request.status, RequestStatus::InApproval);
    assert_eq!(
        w.system_lines(request.id).await,
        [line(1, HistoryEvent::Escalate)]
    );

    // A head who is the requester himself, with nobody above, is «nobody found» too: skipped.
    w.set_head(w.warehouse, Some(w.worker.employee), None)
        .await
        .unwrap();
    let request = w.submit(w.worker.user, "skip", None).await;
    assert_eq!(request.current_step, Some(2));
    assert_eq!(
        w.system_lines(request.id).await,
        [line(1, HistoryEvent::Skip)]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_waiting_request_keeps_its_approver_when_the_head_changes() {
    let w = World::new().await;
    let first = w.person("FIRST", Some(w.warehouse)).await;
    let second = w.person("SECOND", Some(w.warehouse)).await;
    w.set_head(w.warehouse, Some(first.employee), None)
        .await
        .unwrap();
    w.request_type("general", vec![head_step(None), role_step("hr_admin")])
        .await;
    let waiting = w.submit(w.worker.user, "general", None).await;
    w.set_head(w.warehouse, Some(second.employee), None)
        .await
        .unwrap();

    let same = requests::get(&w.engine(), &caller(w.hr), waiting.id)
        .await
        .unwrap()
        .request;
    assert_eq!(same.assignee_membership_id, Some(first.user.membership_id));
    assert_eq!(same.activation, waiting.activation);
    let refused = w.approve(second.user, &waiting).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.approve(first.user, &waiting).await.unwrap();

    let new = w.submit(w.worker.user, "general", None).await;
    assert_eq!(new.assignee_membership_id, Some(second.user.membership_id));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_head_who_cannot_approve_is_passed_and_his_unit_is_listed() {
    let w = World::new().await;
    let head = w.person("HEAD", Some(w.warehouse)).await;
    let boss = w.person("BOSS", Some(w.company)).await;
    let no_user = insert_employee(
        &w.db,
        w.tenant,
        w.legal_entity,
        "NOUSER",
        Some(w.operations),
    )
    .await;
    w.request_type("general", vec![head_step(None), role_step("hr_admin")])
        .await;
    // Nothing set: every unit is listed and nobody covers it (by English name).
    assert_eq!(
        w.without_head().await,
        [
            (w.company, OrgUnitHeadIssue::NoHead, None),
            (w.operations, OrgUnitHeadIssue::NoHead, None),
            (w.warehouse, OrgUnitHeadIssue::NoHead, None),
        ]
    );

    for (unit, employee) in [
        (w.warehouse, head.employee),
        (w.operations, no_user),
        (w.company, boss.employee),
    ] {
        w.set_head(unit, Some(employee), None).await.unwrap();
    }
    assert_eq!(
        w.without_head().await,
        [(w.operations, OrgUnitHeadIssue::NoUser, Some(w.company))]
    );

    // The warehouse head is leaving: no longer a head, though still named on the unit. The next
    // unit's head has no user, so the request goes two units up.
    w.on_notice(head.employee).await;
    assert_eq!(
        w.without_head().await,
        [
            (w.operations, OrgUnitHeadIssue::NoUser, Some(w.company)),
            (w.warehouse, OrgUnitHeadIssue::Inactive, Some(w.company)),
        ]
    );
    let hr = caller(w.hr);
    let unit = org_units::get(&ctx(&w.db, &hr), w.warehouse).await.unwrap();
    let named = unit.head.unwrap();
    assert_eq!(named.employee.id, head.employee);
    assert_eq!(named.issue, Some(OrgUnitHeadIssue::Inactive));
    let request = w.submit(w.worker.user, "general", None).await;
    assert_eq!(
        request.assignee_membership_id,
        Some(boss.user.membership_id)
    );

    // A suspended user cannot approve either: now nobody can, and the HR admin gets it.
    set_membership_status(w.db.app_user(), &boss.user, "suspended").await;
    let request = w.submit(w.worker.user, "general", None).await;
    assert_eq!(request.assignee_role_code.as_deref(), Some("hr_admin"));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_loop_in_the_tree_ends_the_search() {
    let w = World::new().await;
    let boss = w.person("BOSS", None).await;
    // company → operations → company: the service refuses it, two edits at once could still do it.
    w.set_parent(w.company, Some(w.operations)).await;
    w.request_type("general", vec![head_step(None), role_step("hr_admin")])
        .await;
    let request = w.submit(w.worker.user, "general", None).await;
    assert_eq!(request.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_eq!(w.without_head().await.len(), 3);

    // A head inside the loop is still found.
    w.set_head(w.company, Some(boss.employee), None)
        .await
        .unwrap();
    let request = w.submit(w.worker.user, "general", None).await;
    assert_eq!(
        request.assignee_membership_id,
        Some(boss.user.membership_id)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn setting_the_head_is_validated_audited_and_stays_inside_the_company() {
    let w = World::new().await;
    let head = w.person("HEAD", Some(w.warehouse)).await;
    let gone = w.person("GONE", Some(w.warehouse)).await;
    w.on_notice(gone.employee).await;

    // Another company: its unit is a 404, its employee is «not found».
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_entity = insert_legal_entity(&w.db, other).await;
    let other_unit = insert_unit(&w.db, other, "Other", None).await;
    let other_employee = insert_employee(&w.db, other, other_entity, "OTHER", None).await;
    let error = w
        .set_head(other_unit, Some(head.employee), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = w
        .set_head(w.warehouse, Some(other_employee), None)
        .await
        .unwrap_err();
    assert_eq!(code_of(&error), ("employee_id", "NOT_FOUND"));
    // The database refuses it too, whatever the code does.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query(
        "UPDATE org_units SET head_employee_id = $3, head_since = CURRENT_DATE WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.warehouse)
    .bind(other_employee)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    drop(tx);
    let error = error.into_database_error().unwrap();
    assert_eq!(error.code().as_deref(), Some("23503"));
    assert_eq!(error.constraint(), Some("org_units_head_employee_fk"));

    let day = |y, m, d| CivilDate::from_ymd(y, m, d);
    for (employee, since, expected) in [
        (Some(gone.employee), None, ("employee_id", "INACTIVE")),
        (
            Some(head.employee),
            day(2999, 1, 1),
            ("since", "IN_THE_FUTURE"),
        ),
        (
            Some(head.employee),
            day(2019, 12, 31),
            ("since", "BEFORE_HIRE_DATE"),
        ),
        (None, day(2021, 1, 1), ("since", "NOT_ALLOWED")),
    ] {
        let error = w.set_head(w.warehouse, employee, since).await.unwrap_err();
        assert_eq!(code_of(&error), expected);
    }

    // Set, the same again without a date (the recorded day stays, no second audit row), clear.
    let start = day(2024, 5, 1);
    let unit = w
        .set_head(w.warehouse, Some(head.employee), start)
        .await
        .unwrap();
    let named = unit.head.unwrap();
    assert_eq!((named.employee.id, named.issue), (head.employee, None));
    assert_eq!(Some(named.since), start);
    let unit = w
        .set_head(w.warehouse, Some(head.employee), None)
        .await
        .unwrap();
    assert_eq!(Some(unit.head.unwrap().since), start);
    // Editing the unit's name keeps its head.
    let hr = caller(w.hr);
    let unit = org_units::update(
        &ctx(&w.db, &hr),
        &RequestMeta::default(),
        w.warehouse,
        &OrgUnitInput {
            code: None,
            name_ar: "المستودع".into(),
            name_en: "Main warehouse".into(),
            parent_id: Some(w.operations),
        },
    )
    .await
    .unwrap();
    assert!(unit.head.is_some());
    let unit = w.set_head(w.warehouse, None, None).await.unwrap();
    assert_eq!(unit.head, None);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT before_data ->> 'head_employee_id', after_data ->> 'head_employee_id' FROM audit_events \
         WHERE tenant_id = $1 AND entity_id = $2 AND action = 'people.org_unit.set_head' ORDER BY occurred_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.warehouse)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let id = head.employee.to_string();
    assert_eq!(audited, [(None, Some(id.clone())), (Some(id), None)]);

    // Only who may change employees sets a head.
    let worker = caller(w.worker.user);
    let error = heads::set(
        &ctx(&w.db, &worker),
        &RequestMeta::default(),
        w.warehouse,
        &OrgUnitHeadInput {
            employee_id: Some(w.worker.employee),
            since: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// A custom role (every company may add one) with both employee codes at this stored reach.
async fn unit_editor_role(w: &World, code: &str, reach: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $2, $2) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for permission in [people::EMPLOYEE_READ, people::EMPLOYEE_WRITE] {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) VALUES ($1, $2, $3, $4)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(role)
        .bind(permission.code())
        .bind(reach)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

/// T-0191: the departments of one legal entity are those with its employees, former ones included,
/// and the units above them. An unknown entity, another company's, and a reader of another company
/// get nothing.
#[tokio::test]
async fn the_departments_of_a_legal_entity_are_those_with_its_employees() {
    let w = World::new().await;
    let second = insert_legal_entity(&w.db, w.tenant).await;
    let shop = insert_unit(&w.db, w.tenant, "Shop", Some(w.company)).await;
    let archive = insert_unit(&w.db, w.tenant, "Archive", None).await;
    let empty = insert_unit(&w.db, w.tenant, "Empty", Some(w.warehouse)).await;
    insert_employee(&w.db, w.tenant, second, "SHOP1", Some(shop)).await;
    insert_employee(&w.db, w.tenant, second, "NOUNIT", None).await;
    // One department with people of both entities.
    insert_employee(&w.db, w.tenant, second, "MIXED", Some(w.operations)).await;
    let former = insert_employee(&w.db, w.tenant, second, "FORMER", Some(archive)).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-01-31' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(former)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let stranger_tenant = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        stranger_tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let foreign = insert_legal_entity(&w.db, stranger_tenant).await;
    let foreign_unit = insert_unit(&w.db, stranger_tenant, "Foreign", None).await;
    insert_employee(&w.db, stranger_tenant, foreign, "ALIEN", Some(foreign_unit)).await;

    let units = |who: Principal, entity: Option<Uuid>| {
        let db = &w.db;
        async move {
            let caller = caller(who);
            let mut ids: Vec<Uuid> = org_units::list_of(&ctx(db, &caller), entity)
                .await
                .unwrap()
                .items
                .iter()
                .map(|unit| unit.id)
                .collect();
            ids.sort_unstable();
            ids
        }
    };
    let sorted = |mut ids: Vec<Uuid>| {
        ids.sort_unstable();
        ids
    };
    assert_eq!(
        units(w.hr, Some(w.legal_entity)).await,
        sorted(vec![w.company, w.operations, w.warehouse])
    );
    assert_eq!(
        units(w.hr, Some(second)).await,
        sorted(vec![w.company, w.operations, shop, archive])
    );
    assert_eq!(
        units(w.hr, None).await,
        sorted(vec![
            w.company,
            w.operations,
            w.warehouse,
            shop,
            archive,
            empty
        ])
    );
    for nothing in [Uuid::now_v7(), foreign] {
        assert_eq!(units(w.hr, Some(nothing)).await, Vec::<Uuid>::new());
    }
    assert_eq!(units(stranger, Some(second)).await, Vec::<Uuid>::new());
    assert_eq!(units(stranger, Some(foreign)).await, [foreign_unit]);
}

/// T-0183: the org tree belongs to the whole company, and a head is an approver. Changing a unit or
/// its head needs `people.employee.write` company-wide, reading them `people.employee.read`
/// company-wide. A narrower grant is refused, also inside its own team, unit or legal entity.
#[tokio::test]
async fn only_a_company_wide_grant_changes_units_and_their_heads() {
    let w = World::new().await;
    let head = w.person("HEAD", Some(w.warehouse)).await;
    w.set_head(w.warehouse, Some(head.employee), None)
        .await
        .unwrap();
    unit_editor_role(&w, "unit_editor", "ASSIGNED").await;
    unit_editor_role(&w, "team_editor", "TEAM").await;
    let units = || async {
        let hr = caller(w.hr);
        org_units::list(&ctx(&w.db, &hr)).await.unwrap()
    };
    let unit_audits = || async {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'people.org_unit.%'",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    };
    let edited = OrgUnitInput {
        code: None,
        name_ar: "اسم آخر".into(),
        name_en: "Other name".into(),
        parent_id: None,
    };
    let meta = RequestMeta::default();
    let audits = unit_audits().await;

    for (index, (role, scope)) in [
        ("unit_editor", DataScope::Team),
        ("unit_editor", DataScope::OwnSelf),
        ("unit_editor", DataScope::OrgUnit(w.warehouse)),
        ("unit_editor", DataScope::LegalEntity(w.legal_entity)),
        ("team_editor", DataScope::All),
    ]
    .into_iter()
    .enumerate()
    {
        let who = format!("{role} {scope:?}");
        // He works in the warehouse and manages its worker, so the people are in his reach.
        let user = member(w.db.migrator(), w.db.app_user(), w.tenant, &[(role, scope)]).await;
        let employee = insert_employee(
            &w.db,
            w.tenant,
            w.legal_entity,
            &format!("NARROW{index}"),
            Some(w.warehouse),
        )
        .await;
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        people::directory::seed_user_link(&mut tx, employee, user.membership_id)
            .await
            .unwrap();
        sqlx::query("UPDATE employees SET manager_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(w.worker.employee)
            .bind(employee)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        // Read again: the new employee counts in his unit.
        let before = (units().await, audits);

        let narrow = caller(user);
        let ctx = ctx(&w.db, &narrow);
        // Himself, somebody of his team, nobody.
        for employee_id in [Some(employee), Some(w.worker.employee), None] {
            let input = OrgUnitHeadInput {
                employee_id,
                since: None,
            };
            let error = heads::set(&ctx, &meta, w.warehouse, &input)
                .await
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::Forbidden, "{who} {employee_id:?}");
        }
        for (what, refused) in [
            (
                "create",
                org_units::create(&ctx, &meta, &edited).await.map(drop),
            ),
            (
                "update",
                org_units::update(&ctx, &meta, w.warehouse, &edited)
                    .await
                    .map(drop),
            ),
            (
                "delete",
                org_units::delete(&ctx, &meta, w.warehouse).await.map(drop),
            ),
            // The names of the heads are not shown to him either.
            ("list", org_units::list(&ctx).await.map(drop)),
            (
                "list of his entity",
                org_units::list_of(&ctx, Some(w.legal_entity))
                    .await
                    .map(drop),
            ),
            ("get", org_units::get(&ctx, w.warehouse).await.map(drop)),
            ("without head", heads::without_head(&ctx).await.map(drop)),
        ] {
            assert_eq!(
                refused.unwrap_err().code,
                ErrorCode::Forbidden,
                "{who} {what}"
            );
        }
        assert_eq!((units().await, unit_audits().await), before, "{who}");
    }

    // The same role over the whole company: he may, also himself (a small company needs it), and the
    // audit row names him as the one who did it.
    let user = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("unit_editor", DataScope::All)],
    )
    .await;
    let employee =
        insert_employee(&w.db, w.tenant, w.legal_entity, "WIDE", Some(w.operations)).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, employee, user.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let wide = caller(user);
    let unit = heads::set(
        &ctx(&w.db, &wide),
        &meta,
        w.operations,
        &OrgUnitHeadInput {
            employee_id: Some(employee),
            since: None,
        },
    )
    .await
    .unwrap();
    let named = unit.head.unwrap();
    assert_eq!((named.employee.id, named.issue), (employee, None));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT actor_membership_id, after_data ->> 'head_employee_id' FROM audit_events \
         WHERE tenant_id = $1 AND entity_id = $2 AND action = 'people.org_unit.set_head'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.operations)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        audited,
        [(Some(user.membership_id), Some(employee.to_string()))]
    );
    w.db.drop_database().await;
}

// --- T-0236 slice 3: main department head and branch manager ----------------------------------

fn kind_step(actor: StepActor, if_no_actor: Option<IfNoActor>) -> StepSpec {
    StepSpec {
        actor,
        ..head_step(if_no_actor)
    }
}

/// A work location of the company (version 1, no manager).
async fn branch(w: &World, name: &str) -> WorkLocation {
    let caller = caller(w.hr);
    work_locations::create(
        &ctx(&w.db, &caller),
        &RequestMeta::default(),
        &WorkLocationInput {
            code: None,
            name_ar: "فرع".into(),
            name_en: name.into(),
            city: None,
            status: WorkLocationStatus::Active,
            area_id: None,
            time_zone: None,
        },
    )
    .await
    .unwrap()
}

/// One statement as the runtime role: the employee works at this location.
async fn works_at(w: &World, employee: Uuid, location: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET work_location_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(employee)
        .bind(location)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn set_manager(
    w: &World,
    by: Principal,
    location: Uuid,
    employee_id: Option<Uuid>,
    expected_version: i32,
) -> Result<WorkLocation, AppError> {
    let caller = caller(by);
    work_locations::set_head(
        &ctx(&w.db, &caller),
        &RequestMeta::default(),
        location,
        &WorkLocationHeadInput {
            employee_id,
            since: None,
            expected_version,
        },
    )
    .await
}

#[tokio::test]
async fn the_main_department_head_decides_never_a_head_below_and_never_a_party() {
    let w = World::new().await;
    let boss = w.person("BOSS", Some(w.company)).await;
    let middle = w.person("MIDDLE", Some(w.operations)).await;
    w.set_head(w.company, Some(boss.employee), None)
        .await
        .unwrap();
    // A head nearer to the worker: never asked by a MAIN_DEPARTMENT_HEAD step.
    w.set_head(w.operations, Some(middle.employee), None)
        .await
        .unwrap();
    w.request_type(
        "main",
        vec![
            kind_step(StepActor::MainDepartmentHead, None),
            role_step("hr_admin"),
        ],
    )
    .await;

    // The worker in the warehouse: the head of the top unit of his tree.
    let request = w.submit(w.worker.user, "main", None).await;
    assert_eq!(
        request.assignee_membership_id,
        Some(boss.user.membership_id)
    );
    assert!(w.system_lines(request.id).await.is_empty());
    let next = w.approve(boss.user, &request).await.unwrap();
    assert_eq!(next.current_step, Some(2));
    // Somebody in the top unit itself: the same head.
    let own_unit = w.submit(middle.user, "main", None).await;
    assert_eq!(
        own_unit.assignee_membership_id,
        Some(boss.user.membership_id)
    );

    // The head is a party (requester, or the person it is about): nobody, the step rule applies
    // (HR admin; OWNER when HR admin filed it, never a party either); the head below is not asked.
    for (request, fallback) in [
        (w.submit(boss.user, "main", None).await, "hr_admin"),
        (w.submit(w.hr, "main", Some(boss.employee)).await, "owner"),
    ] {
        assert_eq!(request.assignee_membership_id, None);
        assert_eq!(request.assignee_role_code.as_deref(), Some(fallback));
        assert_eq!(
            w.system_lines(request.id).await,
            [(Some(1), HistoryEvent::Escalate, "no_actor".to_owned())]
        );
    }

    // No head on the top unit: SKIP passes the step over, with a visible line.
    w.set_head(w.company, None, None).await.unwrap();
    w.request_type(
        "main_skip",
        vec![
            kind_step(StepActor::MainDepartmentHead, Some(IfNoActor::Skip)),
            role_step("hr_admin"),
        ],
    )
    .await;
    let skipped = w.submit(w.worker.user, "main_skip", None).await;
    assert_eq!(skipped.current_step, Some(2));
    assert_eq!(
        w.system_lines(skipped.id).await,
        [(Some(1), HistoryEvent::Skip, "no_actor".to_owned())]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_branch_manager_decides_and_without_one_the_step_rule_applies() {
    let w = World::new().await;
    let jeddah = branch(&w, "Jeddah").await;
    let manager = w.person("MANAGER", Some(w.warehouse)).await;
    let elsewhere = w.person("ELSEWHERE", Some(w.warehouse)).await;
    works_at(&w, w.worker.employee, jeddah.id).await;
    works_at(&w, manager.employee, jeddah.id).await;
    // The department head of the worker must not answer a BRANCH_MANAGER step.
    w.set_head(w.warehouse, Some(elsewhere.employee), None)
        .await
        .unwrap();
    let named = set_manager(&w, w.hr, jeddah.id, Some(manager.employee), 1)
        .await
        .unwrap();
    let head = named.head.unwrap();
    assert_eq!((head.employee.id, head.issue), (manager.employee, None));
    w.request_type(
        "branch",
        vec![
            kind_step(StepActor::BranchManager, None),
            role_step("hr_admin"),
        ],
    )
    .await;
    w.request_type(
        "branch_skip",
        vec![
            kind_step(StepActor::BranchManager, Some(IfNoActor::Skip)),
            role_step("hr_admin"),
        ],
    )
    .await;

    let request = w.submit(w.worker.user, "branch", None).await;
    assert_eq!(
        request.assignee_membership_id,
        Some(manager.user.membership_id)
    );
    let next = w.approve(manager.user, &request).await.unwrap();
    assert_eq!(next.current_step, Some(2));

    // The manager's own request: never himself, HR admin.
    let own = w.submit(manager.user, "branch", None).await;
    assert_eq!(own.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_eq!(
        w.system_lines(own.id).await,
        [(Some(1), HistoryEvent::Escalate, "no_actor".to_owned())]
    );
    // No location (ELSEWHERE): nobody; SKIP passes the step over.
    let skipped = w.submit(elsewhere.user, "branch_skip", None).await;
    assert_eq!(skipped.current_step, Some(2));
    assert_eq!(
        w.system_lines(skipped.id).await,
        [(Some(1), HistoryEvent::Skip, "no_actor".to_owned())]
    );
    // A manager who left can no longer approve: nobody.
    w.on_notice(manager.employee).await;
    let after = w.submit(w.worker.user, "branch", None).await;
    assert_eq!(after.assignee_role_code.as_deref(), Some("hr_admin"));
    w.db.drop_database().await;
}

/// One statement as the runtime role: a row of `sql` ($1 tenant, $2 name, $3 manager), its id.
async fn insert_managed(w: &World, sql: &'static str, name: &str, manager: Uuid) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id = sqlx::query_scalar(sql)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(name)
        .bind(manager)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// One statement as the runtime role: `sql` with $1 tenant, $2 and $3.
async fn link(w: &World, sql: &'static str, one: Uuid, other: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(sql)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(one)
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

const INSERT_GROUP: &str = "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind, manager_employee_id) \
     VALUES ($1, $2, $2, 'STATIC', $3) RETURNING id";
const ADD_MEMBER: &str = "INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
     VALUES ($1, $2, $3, 'INCLUDE')";

/// T-0236 G7a: each of the three kinds asks only its own manager; never a party, never one who left.
#[tokio::test]
async fn the_managers_of_area_business_unit_and_group_decide() {
    let w = World::new().await;
    let riyadh = branch(&w, "Riyadh").await;
    works_at(&w, w.worker.employee, riyadh.id).await;
    let area_manager = w.person("AREA", None).await;
    let unit_manager = w.person("UNIT", None).await;
    let group_manager = w.person("GROUP", None).await;
    let area = insert_managed(
        &w,
        "INSERT INTO areas (tenant_id, name_ar, name_en, country, manager_employee_id) \
         VALUES ($1, $2, $2, 'SAU', $3) RETURNING id",
        "Central",
        area_manager.employee,
    )
    .await;
    link(
        &w,
        "UPDATE work_locations SET area_id = $3 WHERE tenant_id = $1 AND id = $2",
        riyadh.id,
        area,
    )
    .await;
    let unit = insert_managed(
        &w,
        "INSERT INTO business_units (tenant_id, name_ar, name_en, manager_employee_id) \
         VALUES ($1, $2, $2, $3) RETURNING id",
        "Retail",
        unit_manager.employee,
    )
    .await;
    let group = insert_managed(&w, INSERT_GROUP, "Drivers", group_manager.employee).await;
    link(&w, ADD_MEMBER, group, w.worker.employee).await;
    for manager in [area_manager, unit_manager, group_manager] {
        works_at(&w, manager.employee, riyadh.id).await;
        link(&w, ADD_MEMBER, group, manager.employee).await;
    }
    for person in [w.worker, area_manager, unit_manager, group_manager] {
        link(
            &w,
            "UPDATE employees SET business_unit_id = $3 WHERE tenant_id = $1 AND id = $2",
            person.employee,
            unit,
        )
        .await;
    }
    // The department head is asked by none of them.
    let head = w.person("HEAD", Some(w.warehouse)).await;
    w.set_head(w.warehouse, Some(head.employee), None)
        .await
        .unwrap();

    for (code, actor, manager) in [
        ("area", StepActor::AreaManager, area_manager),
        (
            "business_unit",
            StepActor::BusinessUnitManager,
            unit_manager,
        ),
        ("group", StepActor::GroupManager, group_manager),
    ] {
        w.request_type(code, vec![kind_step(actor, None), role_step("hr_admin")])
            .await;
        let request = w.submit(w.worker.user, code, None).await;
        assert_eq!(
            request.assignee_membership_id,
            Some(manager.user.membership_id),
            "{code}"
        );
        let next = w.approve(manager.user, &request).await.unwrap();
        assert_eq!(next.current_step, Some(2), "{code}");
        // The manager's own request never comes to himself.
        let own = w.submit(manager.user, code, None).await;
        assert_eq!(own.assignee_role_code.as_deref(), Some("hr_admin"));
        let nobody = [(Some(1), HistoryEvent::Escalate, "no_actor".to_owned())];
        assert_eq!(w.system_lines(own.id).await, nobody, "{code}");
        // Nor does one of a person outside the area, unit or group.
        let outside = w.submit(head.user, code, None).await;
        assert_eq!(w.system_lines(outside.id).await, nobody, "{code}");
        w.on_notice(manager.employee).await;
        let after = w.submit(w.worker.user, code, None).await;
        assert_eq!(w.system_lines(after.id).await, nobody, "{code}");
    }
    w.db.drop_database().await;
}

/// Several groups: the oldest one whose manager can approve answers; a group without a manager, or one he is
/// no member of, is not asked.
#[tokio::test]
async fn of_several_groups_the_oldest_with_an_able_manager_answers() {
    let w = World::new().await;
    let [stranger, first, second] = [
        w.person("STRANGER", None).await,
        w.person("FIRST", None).await,
        w.person("SECOND", None).await,
    ];
    let mut groups = Vec::new();
    for (name, manager) in [("Not his", stranger), ("Older", first), ("Younger", second)] {
        groups.push(insert_managed(&w, INSERT_GROUP, name, manager.employee).await);
    }
    for group in &groups[1..] {
        link(&w, ADD_MEMBER, *group, w.worker.employee).await;
    }
    w.request_type(
        "group",
        vec![
            kind_step(StepActor::GroupManager, None),
            role_step("hr_admin"),
        ],
    )
    .await;
    let request = w.submit(w.worker.user, "group", None).await;
    assert_eq!(
        request.assignee_membership_id,
        Some(first.user.membership_id)
    );
    w.on_notice(first.employee).await;
    let request = w.submit(w.worker.user, "group", None).await;
    assert_eq!(
        request.assignee_membership_id,
        Some(second.user.membership_id)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_branch_manager_is_set_with_the_version_read_and_stays_inside_the_company() {
    let w = World::new().await;
    let jeddah = branch(&w, "Jeddah").await;
    assert_eq!((jeddah.version, jeddah.head.clone()), (1, None));
    let manager = w.person("MANAGER", Some(w.warehouse)).await;

    // A stale version: refused, nothing written.
    let error = set_manager(&w, w.hr, jeddah.id, Some(manager.employee), 2)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(code_of(&error), ("expected_version", "STALE_VERSION"));

    // Another company: its location is a 404, its employee is «not found».
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_entity = insert_legal_entity(&w.db, other).await;
    let other_employee = insert_employee(&w.db, other, other_entity, "OTHER", None).await;
    let error = set_manager(&w, w.hr, jeddah.id, Some(other_employee), 1)
        .await
        .unwrap_err();
    assert_eq!(code_of(&error), ("employee_id", "NOT_FOUND"));
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let other_location: Uuid = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'فرع', 'Other') RETURNING id",
    )
    .bind(other.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let error = set_manager(&w, w.hr, other_location, Some(manager.employee), 1)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // The database refuses another company's employee too, whatever the code does.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query(
        "UPDATE work_locations SET head_employee_id = $3, head_since = CURRENT_DATE WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(jeddah.id)
    .bind(other_employee)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    drop(tx);
    let error = error.into_database_error().unwrap();
    assert_eq!(error.code().as_deref(), Some("23503"));
    assert_eq!(error.constraint(), Some("work_locations_head_employee_fk"));

    // Only who may change employees names a manager.
    let error = set_manager(&w, w.worker.user, jeddah.id, Some(manager.employee), 1)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Set (version 2), the same again changes nothing, cleared (version 3); two audit rows.
    let set = set_manager(&w, w.hr, jeddah.id, Some(manager.employee), 1)
        .await
        .unwrap();
    assert_eq!(set.version, 2);
    assert_eq!(set.head.as_ref().unwrap().employee.id, manager.employee);
    let again = set_manager(&w, w.hr, jeddah.id, Some(manager.employee), 2)
        .await
        .unwrap();
    assert_eq!(again.version, 2);
    let cleared = set_manager(&w, w.hr, jeddah.id, None, 2).await.unwrap();
    assert_eq!((cleared.version, cleared.head), (3, None));
    // A field edit moves the version as well, so a manager change read before it is stale.
    let caller = caller(w.hr);
    let renamed = work_locations::update(
        &ctx(&w.db, &caller),
        &RequestMeta::default(),
        jeddah.id,
        &WorkLocationInput {
            code: None,
            name_ar: "فرع".into(),
            name_en: "Jeddah 2".into(),
            city: None,
            status: WorkLocationStatus::Active,
            area_id: None,
            time_zone: None,
        },
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    assert_eq!(renamed.version, 4);
    let error = set_manager(&w, w.hr, jeddah.id, Some(manager.employee), 3)
        .await
        .unwrap_err();
    assert_eq!(code_of(&error), ("expected_version", "STALE_VERSION"));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT before_data ->> 'head_employee_id', after_data ->> 'head_employee_id' FROM audit_events \
         WHERE tenant_id = $1 AND entity_id = $2 AND action = 'people.work_location.set_head' ORDER BY occurred_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(jeddah.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let id = manager.employee.to_string();
    assert_eq!(audited, [(None, Some(id.clone())), (Some(id), None)]);
    w.db.drop_database().await;
}

/// T-0298: who decides a request sees where its sender works; the person it is about does not when somebody else sent it.
#[tokio::test]
async fn a_request_says_where_its_sender_works() {
    use approvals::org::RequesterEmploymentKind;

    let w = World::new().await;
    w.request_type("leave", vec![role_step("hr_admin")]).await;
    let jeddah = branch(&w, "Jeddah").await;
    works_at(&w, w.worker.employee, jeddah.id).await;
    let sent = w.submit(w.worker.user, "leave", None).await;
    let work = async |who, id| {
        requests::get(&w.engine(), &caller(who), id)
            .await
            .unwrap()
            .requester_work
    };
    let shown = work(w.hr, sent.id).await.unwrap();
    let department = shown.department.unwrap();
    assert_eq!(
        (department.id, department.name_en.as_str()),
        (w.warehouse, "Warehouse")
    );
    assert_eq!(shown.work_location.unwrap().id, jeddah.id);
    assert_eq!(shown.employment_kind, None);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, basic_salary, \
           employment_kind) VALUES ($1, $2, 'FIXED', DATE '2026-01-01', DATE '2027-12-31', 20, 100000, 'PART_TIME')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.worker.employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for reader in [w.hr, w.worker.user] {
        let shown = work(reader, sent.id).await.unwrap();
        assert_eq!(
            shown.employment_kind,
            Some(RequesterEmploymentKind::PartTime)
        );
    }

    // Sent about the worker by a colleague of the HR department: nothing of the colleague for the worker.
    let (db, tenant) = (&w.db, w.tenant);
    let colleague =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let employee =
        insert_employee(db, tenant, w.legal_entity, "COLLEAGUE", Some(w.operations)).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, employee, colleague.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let about = w.submit(colleague, "leave", Some(w.worker.employee)).await;
    assert_eq!(work(w.worker.user, about.id).await, None);
    let shown = work(colleague, about.id).await.unwrap();
    assert_eq!(shown.department.unwrap().id, w.operations);
}
