//! T-0257 slice 1, the employee's resignation request against a real PostgreSQL (TestDb): the kind is
//! off until the company switches it on and gives it a chain; an approved request opens exactly one
//! exit case tied to it both ways (also when the decision is delivered twice); a withdrawn or refused
//! one opens none; withdrawal until the final approval whatever the type's cancel setting; the notice
//! figures reach the approver as facts; the note stays out of the audit, the facts and the lists; the
//! database's own guards and tenant isolation. Synthetic data only. Today is 2026-12-11 (FakeClock).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::config::{ChainInput, RequestTypeUpdate, SubmitMode};
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use eos::Eos;
use eos::exit_cases::{ExitCancelInput, ExitCancelReason, ExitCaseInput, ExitCaseStatus};
use eos::exit_list::ExitCaseFilter;
use eos::exit_rules::{ExitInitiatedBy, ExitLegalReason};
use eos::resignations::{
    self, ResignationCaseProblem, ResignationFilter, ResignationReason, ResignationRequest,
    ResignationRequestInput, ResignationStatus,
};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use serde_json::json;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    loans::PERMISSIONS,
    custody::PERMISSIONS,
    eos::PERMISSIONS,
]);
const NOTE: &str = "Synthetic private words of the employee";

struct World {
    db: TestDb,
    tenant: TenantContext,
    eos: Eos,
    owner: Principal,
    hr: Principal,
    officer: Principal,
    /// An employee with a file and an indefinite contract.
    staff: Principal,
    staff_employee: Uuid,
    /// A second employee with a file, on a fixed term.
    other: Principal,
    other_employee: Uuid,
    /// A member without an employee file.
    unlinked: Principal,
    /// HR admin of another company.
    stranger: Principal,
    /// The other company, and an employee of it with a file of his own.
    elsewhere: TenantContext,
    foreign_staff: Principal,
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

fn day(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_naive(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

fn codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

fn one(field: &str, code: &str) -> Vec<(String, String)> {
    vec![(field.to_owned(), code.to_owned())]
}

async fn employee(
    db: &TestDb,
    tenant: &TenantContext,
    entity: Uuid,
    code: &str,
    contract: &str,
) -> Uuid {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) RETURNING id",
    )
    .bind(t)
    .bind(code)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
         basic_salary) VALUES ($1, $2, $3, DATE '2020-01-01', \
         CASE WHEN $3 = 'FIXED' THEN DATE '2027-12-31' END, 40, 1000000)",
    )
    .bind(t)
    .bind(id)
    .bind(contract)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn legal_entity(db: &TestDb, tenant: &TenantContext) -> Uuid {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    entity
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let elsewhere = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let member = |role| member_with_role(db.migrator(), db.app_user(), tenant, role);
    let owner = member(DefaultRole::Owner).await;
    let hr = member(DefaultRole::HrAdmin).await;
    let officer = member(DefaultRole::HrOfficer).await;
    let staff = member(DefaultRole::Employee).await;
    let other = member(DefaultRole::Employee).await;
    let unlinked = member(DefaultRole::Employee).await;
    let stranger = member_with_role(
        db.migrator(),
        db.app_user(),
        elsewhere,
        DefaultRole::HrAdmin,
    )
    .await;
    let foreign_staff = member_with_role(
        db.migrator(),
        db.app_user(),
        elsewhere,
        DefaultRole::Employee,
    )
    .await;
    let entity = legal_entity(&db, &tenant).await;
    let foreign_entity = legal_entity(&db, &elsewhere).await;
    let foreign_employee = employee(&db, &elsewhere, foreign_entity, "R-001", "INDEFINITE").await;
    let mut tx = db.app_user().begin_tenant(&elsewhere).await.unwrap();
    people::directory::seed_user_link(&mut tx, foreign_employee, foreign_staff.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let staff_employee = employee(&db, &tenant, entity, "R-001", "INDEFINITE").await;
    let other_employee = employee(&db, &tenant, entity, "R-002", "FIXED").await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, staff_employee, staff.membership_id)
        .await
        .unwrap();
    people::directory::seed_user_link(&mut tx, other_employee, other.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        eos: Eos::new(db.app_user().clone(), clock),
        db,
        tenant,
        owner,
        hr,
        officer,
        staff,
        staff_employee,
        other,
        other_employee,
        unlinked,
        stranger,
        elsewhere,
        foreign_staff,
    }
}

/// The type's row as HR finds it (created switched off, without a chain).
async fn type_id(w: &World) -> Uuid {
    resignations::settings(&w.eos, &caller(&w.hr))
        .await
        .unwrap()
        .request_type_id
}

async fn set_type(w: &World, enabled: bool, requester_can_cancel: bool) {
    let builtin = resignations::resignation_type();
    approvals::config::update_type(
        &w.eos.approvals,
        &caller(&w.hr),
        &meta(),
        type_id(w).await,
        &RequestTypeUpdate {
            name_ar: builtin.name_ar.to_owned(),
            name_en: builtin.name_en.to_owned(),
            enabled: false,
            submit_mode: SubmitMode::OwnSelf,
            category: None,
            description_ar: None,
            description_en: None,
            submit_limit: None,
            requester_can_cancel: Some(requester_can_cancel),
            reference_prefix: None,
        },
    )
    .await
    .unwrap();
    if enabled {
        // Nobody may switch the kind on through the api yet (s938-1): the test writes it.
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query(
            "UPDATE approval_request_types SET enabled = true WHERE tenant_id = $1 AND code = 'resignation'",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

/// The company's own chain: here the owner role decides (any chain would do; the server names none).
async fn give_chain(w: &World) {
    approvals::config::create_chain(
        &w.eos.approvals,
        &caller(&w.hr),
        &meta(),
        type_id(w).await,
        &ChainInput {
            after_actions: None,
            name: "Company chain".to_owned(),
            priority: 0,
            condition: None,
            steps: eos::approval_type().default_steps,
            active: true,
        },
    )
    .await
    .unwrap();
}

async fn deactivate(w: &World, employee: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-12-10' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn decide(w: &World, approval: Uuid, decision: Decision) -> Result<(), AppError> {
    let engine = &w.eos.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), approval).await?;
    let input = DecisionInput {
        decision,
        activation: detail.request.activation,
        comment: (decision != Decision::Approve).then(|| "Synthetic answer".to_owned()),
    };
    approvals::requests::decide(engine, &caller(&w.owner), &meta(), approval, &input)
        .await
        .map(|_| ())
}

async fn send_again(
    w: &World,
    engine: &approvals::Approvals,
    approval: Uuid,
) -> Result<(), AppError> {
    let input = approvals::requests::ResubmitInput {
        facts: None,
        answers: None,
        comment: None,
    };
    approvals::requests::resubmit(engine, &caller(&w.staff), &meta(), approval, &input)
        .await
        .map(|_| ())
}

async fn cancel_case(
    w: &World,
    case: &eos::exit_cases::ExitCase,
    reason: ExitCancelReason,
    note: Option<&str>,
) -> Result<eos::exit_cases::ExitCase, AppError> {
    let input = ExitCancelInput {
        version: case.version,
        reason,
        note: note.map(str::to_owned),
    };
    eos::exit_cases::cancel(&w.eos, &caller(&w.hr), &meta(), case.id, &input).await
}

async fn switch_on(w: &World) {
    set_type(w, true, true).await;
    give_chain(w).await;
}

fn asking(last: CivilDate) -> ResignationRequestInput {
    ResignationRequestInput {
        last_working_day: last,
        reason_code: ResignationReason::Other,
        reason_note: Some(NOTE.to_owned()),
    }
}

async fn ask(w: &World, who: &Principal, last: CivilDate) -> Result<ResignationRequest, AppError> {
    resignations::create(&w.eos, &caller(who), &meta(), &asking(last)).await
}

/// The owner answers the approval request; the worker applies it.
async fn answer(w: &World, approval: Uuid, decision: Decision) {
    decide(w, approval, decision).await.unwrap();
    drain(w).await;
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    let job = || eos::resignation_decision::DECISION_JOB;
    registry
        .register_job(
            job(),
            eos::resignation_decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry.subscribe(event, job(), Retry::UpTo(3)).unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("resignations-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

async fn count(w: &World, sql: &'static str) -> i64 {
    count_in(w, &w.tenant, sql).await
}

async fn count_in(w: &World, tenant: &TenantContext, sql: &'static str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(tenant).await.unwrap();
    let n = sqlx::query_scalar(sql)
        .bind(tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    n
}

/// A decision event as the approvals engine writes it, put into `tenant`'s outbox by hand.
async fn forge_approval(w: &World, tenant: &TenantContext, approval: Uuid, record: Uuid) {
    let mut tx = w.db.app_worker().begin_tenant(tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO outbox_events (tenant_id, event_type, payload) VALUES ($1, 'request.approved', $2)",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(json!({"request_id": approval, "request_type_code": "resignation", "module": "exit",
        "entity_ref": record}))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

const CASES: &str = "SELECT count(*) FROM exit_cases WHERE tenant_id = $1";
const REQUESTS: &str = "SELECT count(*) FROM resignation_requests WHERE tenant_id = $1";

async fn hr_reads(w: &World, id: Uuid) -> ResignationRequest {
    resignations::get(&w.eos, &caller(&w.hr), id).await.unwrap()
}

async fn approval_status(w: &World, approval: Uuid) -> RequestStatus {
    approvals::requests::get(&w.eos.approvals, &caller(&w.owner), approval)
        .await
        .unwrap()
        .request
        .status
}

/// Nothing can be asked until the company has switched the kind on AND given it a chain; the server
/// names no approver of its own.
#[tokio::test]
async fn the_kind_is_off_until_the_company_switches_it_on_and_gives_it_a_chain() {
    let w = world().await;
    let last = day(2026, 12, 31);
    let mine = resignations::mine(&w.eos, &caller(&w.staff)).await.unwrap();
    assert!(!mine.available);
    assert!(mine.items.is_empty());
    let refused = ask(&w, &w.staff, last).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(codes(&refused), one("request_type_code", "NOT_AVAILABLE"));

    let settings = resignations::settings(&w.eos, &caller(&w.hr))
        .await
        .unwrap();
    assert!(!settings.enabled && !settings.available);
    assert_eq!(settings.active_chains, 0);
    // No chain was made for the company.
    let chains = "SELECT count(*) FROM approval_chains WHERE tenant_id = $1";
    assert_eq!(count(&w, chains).await, 0);

    // Switched on without a chain: still nothing to ask.
    set_type(&w, true, true).await;
    let settings = resignations::settings(&w.eos, &caller(&w.hr))
        .await
        .unwrap();
    assert!(settings.enabled && !settings.available);
    let refused = ask(&w, &w.staff, last).await.unwrap_err();
    assert_eq!(codes(&refused), one("request_type_code", "NOT_AVAILABLE"));

    // A chain, but switched off again: the same.
    give_chain(&w).await;
    set_type(&w, false, true).await;
    let refused = ask(&w, &w.staff, last).await.unwrap_err();
    assert_eq!(codes(&refused), one("request_type_code", "NOT_AVAILABLE"));
    assert_eq!(count(&w, REQUESTS).await, 0);

    set_type(&w, true, true).await;
    let settings = resignations::settings(&w.eos, &caller(&w.hr))
        .await
        .unwrap();
    assert!(settings.available);
    assert_eq!(settings.active_chains, 1);
    assert!(
        resignations::mine(&w.eos, &caller(&w.staff))
            .await
            .unwrap()
            .available
    );
    // A member without an employee file is never offered it.
    let nobody = resignations::mine(&w.eos, &caller(&w.unlinked))
        .await
        .unwrap();
    assert!(!nobody.available);
    let created = ask(&w, &w.staff, last).await.unwrap();
    assert_eq!(created.status, ResignationStatus::Pending);
    // The switch is the company's: only who reads exit cases sees it.
    let denied = resignations::settings(&w.eos, &caller(&w.officer))
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// s876-2: an employee who is no longer active sends nothing, although his login still works.
#[tokio::test]
async fn an_inactive_employee_cannot_send_a_resignation() {
    let w = world().await;
    switch_on(&w).await;
    deactivate(&w, w.staff_employee).await;
    let refused = ask(&w, &w.staff, day(2026, 12, 31)).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::ValidationFailed);
    assert_eq!(codes(&refused), one("employee_id", "INACTIVE"));
    assert_eq!(count(&w, REQUESTS).await, 0);
    // An active one of the same company does.
    ask(&w, &w.other, day(2026, 12, 31)).await.unwrap();
    w.db.drop_database().await;
}

/// s876-3: a company that made its own type with the code before that was refused: no request is taken,
/// instead of one that waits for good.
#[tokio::test]
async fn a_company_type_with_the_code_takes_no_resignation() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
         VALUES ($1, 'resignation', 'طلب الشركة', 'Company request')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    switch_on(&w).await;
    let settings = resignations::settings(&w.eos, &caller(&w.hr))
        .await
        .unwrap();
    assert!(settings.enabled && settings.active_chains == 1);
    assert!(!settings.available);
    let mine = resignations::mine(&w.eos, &caller(&w.staff)).await.unwrap();
    assert!(!mine.available);
    let refused = ask(&w, &w.staff, day(2026, 12, 31)).await.unwrap_err();
    assert_eq!(codes(&refused), one("request_type_code", "NOT_AVAILABLE"));
    assert_eq!(count(&w, REQUESTS).await, 0);
    w.db.drop_database().await;
}

/// The whole path: the notice figures are stored and reach the approver, the note reaches nobody but
/// him and HR, the final approval opens ONE exit case tied to the request both ways, and a decision
/// delivered again opens no second one.
#[tokio::test]
async fn an_approved_resignation_opens_exactly_one_exit_case_linked_both_ways() {
    let w = world().await;
    switch_on(&w).await;
    let created = ask(&w, &w.staff, day(2026, 12, 31)).await.unwrap();
    assert_eq!(created.employee_id, w.staff_employee);
    assert_eq!(created.requested_on, day(2026, 12, 11));
    assert_eq!(created.reason_note.as_deref(), Some(NOTE));
    // Art. 75: 30 days under an indefinite contract; 11 to 31 December is 20 days of notice (the 11th is not one).
    assert_eq!(
        (
            created.notice_required_days,
            created.notice_given_days,
            created.notice_shortfall_days
        ),
        (30, 20, 10)
    );
    assert_eq!(created.exit_case_id, None);
    let approval = created.approval_request_id.unwrap();
    let detail = approvals::requests::get(&w.eos.approvals, &caller(&w.owner), approval)
        .await
        .unwrap();
    assert_eq!(
        detail.request.facts,
        json!({"last_working_day": "2026-12-31", "notice_required_days": 30,
            "notice_given_days": 20, "notice_shortfall_days": 10})
    );
    // The reason is not among them: it stays on the request itself.
    assert!(detail.request.facts.get("reason_code").is_none());
    assert_eq!(count(&w, CASES).await, 0);

    answer(&w, approval, Decision::Approve).await;
    let approved = hr_reads(&w, created.id).await;
    assert_eq!(approved.status, ResignationStatus::Approved);
    assert_eq!(approved.case_problem, None);
    assert!(approved.decided_at.is_some());
    // d876-1: the final approval is the acceptance, with its day; nothing is open any more.
    assert_eq!(created.open_days, Some(0));
    assert_eq!(created.accepted_on, None);
    assert_eq!(approved.accepted_on, Some(day(2026, 12, 11)));
    assert_eq!(approved.open_days, None);
    assert_eq!(approved.withdrawal_recorded_on, None);
    let case_id = approved.exit_case_id.unwrap();
    assert_eq!(count(&w, CASES).await, 1);
    let case = eos::exit_cases::get(&w.eos, &caller(&w.hr), case_id)
        .await
        .unwrap();
    assert_eq!(case.employee_id, w.staff_employee);
    assert_eq!(case.status, ExitCaseStatus::Draft);
    assert_eq!(case.legal_reason, ExitLegalReason::Resignation);
    assert_eq!(case.initiated_by, ExitInitiatedBy::Employee);
    assert_eq!(case.notice_date, day(2026, 12, 11));
    assert_eq!(case.resignation_submitted_on, Some(day(2026, 12, 11)));
    assert_eq!(case.last_working_day, day(2026, 12, 31));
    assert_eq!(
        (case.notice_required_days, case.notice_given_days),
        (30, 20)
    );
    assert_eq!(case.resignation_request_id, Some(created.id));
    assert_eq!(case.resignation_accepted_on, Some(day(2026, 12, 11)));
    // The system opened it: the history has one row without an actor.
    assert_eq!(case.events.len(), 1);
    assert_eq!(case.events[0].actor_membership_id, None);

    // The same decision delivered again: nothing moves.
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO outbox_events (tenant_id, event_type, payload) \
         SELECT tenant_id, event_type, payload FROM outbox_events \
         WHERE tenant_id = $1 AND event_type = 'request.approved'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    drain(&w).await;
    assert_eq!(count(&w, CASES).await, 1);
    assert_eq!(hr_reads(&w, created.id).await.exit_case_id, Some(case_id));

    // He reads his own with the note; HR's list carries none; the audit and the request never did.
    let mine = resignations::mine(&w.eos, &caller(&w.staff)).await.unwrap();
    assert_eq!(mine.items.len(), 1);
    assert_eq!(mine.items[0].reason_note.as_deref(), Some(NOTE));
    assert_eq!(approved.reason_note.as_deref(), Some(NOTE));
    let page = PageRequest::new(None, None).unwrap();
    let filter = ResignationFilter {
        status: Some(ResignationStatus::Approved),
        employee_id: Some(w.staff_employee),
    };
    let listed = resignations::list(&w.eos, &caller(&w.hr), filter, &page)
        .await
        .unwrap();
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, created.id);
    assert_eq!(listed.items[0].reason_note, None);
    let pending = ResignationFilter {
        status: Some(ResignationStatus::Pending),
        employee_id: None,
    };
    let none = resignations::list(&w.eos, &caller(&w.hr), pending, &page)
        .await
        .unwrap();
    assert!(none.items.is_empty());
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let written: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(before_data::text, '') || coalesce(after_data::text, '') FROM audit_events WHERE tenant_id = $1 \
         UNION ALL SELECT facts::text FROM approval_requests WHERE tenant_id = $1 \
         UNION ALL SELECT changes::text FROM exit_case_events WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(written.len() >= 4);
    assert!(written.iter().all(|text| !text.contains(NOTE)));

    // With an open case nothing new is asked; once approved it is not withdrawn.
    let again = ask(&w, &w.staff, day(2027, 1, 31)).await.unwrap_err();
    assert_eq!(codes(&again), one("employee_id", "OPEN_CASE"));
    let late = resignations::withdraw(&w.eos, &caller(&w.staff), &meta(), created.id)
        .await
        .unwrap_err();
    assert_eq!(codes(&late), one("status", "NOT_PENDING"));
    w.db.drop_database().await;
}

/// Leaving today: the day the request is sent is not a day of notice, so 0 days are given and the
/// whole notice (30 days, indefinite contract) is missing. The request is stored and sent (the
/// database refused 0 before migration 0118), the approver reads the same two numbers, and the case
/// opened on approval says the same.
#[tokio::test]
async fn a_resignation_for_today_is_taken_with_no_day_of_notice() {
    let w = world().await;
    switch_on(&w).await;
    let created = ask(&w, &w.staff, day(2026, 12, 11)).await.unwrap();
    assert_eq!(created.requested_on, day(2026, 12, 11));
    assert_eq!(created.last_working_day, day(2026, 12, 11));
    assert_eq!(
        (
            created.notice_required_days,
            created.notice_given_days,
            created.notice_shortfall_days
        ),
        (30, 0, 30)
    );
    let approval = created.approval_request_id.unwrap();
    let detail = approvals::requests::get(&w.eos.approvals, &caller(&w.owner), approval)
        .await
        .unwrap();
    assert_eq!(
        detail.request.facts,
        json!({"last_working_day": "2026-12-11", "notice_required_days": 30,
            "notice_given_days": 0, "notice_shortfall_days": 30})
    );
    answer(&w, approval, Decision::Approve).await;
    let approved = hr_reads(&w, created.id).await;
    let case = eos::exit_cases::get(&w.eos, &caller(&w.hr), approved.exit_case_id.unwrap())
        .await
        .unwrap();
    assert_eq!(
        (
            case.notice_required_days,
            case.notice_given_days,
            case.notice_shortfall_days
        ),
        (30, 0, 30)
    );
}

/// A withdrawn request and a refused one open no case. He withdraws until the final approval, also
/// when the company forbade requesters to cancel their requests of this type.
#[tokio::test]
async fn a_withdrawn_or_refused_resignation_opens_no_case() {
    let w = world().await;
    set_type(&w, true, false).await;
    give_chain(&w).await;
    // A fixed term owes no notice.
    let first = ask(&w, &w.other, day(2026, 12, 20)).await.unwrap();
    assert_eq!(
        (
            first.notice_required_days,
            first.notice_given_days,
            first.notice_shortfall_days
        ),
        (0, 9, 0)
    );
    let approval = first.approval_request_id.unwrap();
    // One waits already.
    let second = ask(&w, &w.other, day(2026, 12, 25)).await.unwrap_err();
    assert_eq!(second.code, ErrorCode::Conflict);
    assert_eq!(codes(&second), one("status", "REQUEST_OPEN"));
    // Somebody else's request does not exist for him.
    let foreign = resignations::withdraw(&w.eos, &caller(&w.staff), &meta(), first.id)
        .await
        .unwrap_err();
    assert_eq!(foreign.code, ErrorCode::NotFound);

    let withdrawn = resignations::withdraw(&w.eos, &caller(&w.other), &meta(), first.id)
        .await
        .unwrap();
    assert_eq!(withdrawn.status, ResignationStatus::Withdrawn);
    assert_eq!(
        approval_status(&w, approval).await,
        RequestStatus::Cancelled
    );
    drain(&w).await;
    assert_eq!(
        hr_reads(&w, first.id).await.status,
        ResignationStatus::Withdrawn
    );
    assert_eq!(count(&w, CASES).await, 0);
    let twice = resignations::withdraw(&w.eos, &caller(&w.other), &meta(), first.id)
        .await
        .unwrap_err();
    assert_eq!(codes(&twice), one("status", "NOT_PENDING"));

    // A new one may follow; the approver refuses it.
    let next = ask(&w, &w.other, day(2026, 12, 25)).await.unwrap();
    answer(&w, next.approval_request_id.unwrap(), Decision::Reject).await;
    let refused = hr_reads(&w, next.id).await;
    assert_eq!(refused.status, ResignationStatus::Rejected);
    assert_eq!(refused.exit_case_id, None);
    assert_eq!(count(&w, CASES).await, 0);

    // The approval request of a third one is cancelled from the approvals side: CANCELLED, no case.
    let third = ask(&w, &w.other, day(2026, 12, 28)).await.unwrap();
    approvals::requests::cancel(
        &w.eos.approvals,
        &caller(&w.owner),
        &meta(),
        third.approval_request_id.unwrap(),
        &approvals::requests::CancelInput { comment: None },
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(
        hr_reads(&w, third.id).await.status,
        ResignationStatus::Cancelled
    );
    assert_eq!(count(&w, CASES).await, 0);
    assert_eq!(count(&w, REQUESTS).await, 3);

    // A decided request keeps its status (the database's own guard).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query("UPDATE resignation_requests SET status = 'APPROVED' WHERE id = $1")
        .bind(first.id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let sqlx::Error::Database(error) = error else {
        panic!("unexpected error {error}");
    };
    assert_eq!(error.code().as_deref(), Some("23514"));
    // An open transaction would keep `drop_database` waiting for its connection.
    drop(tx);
    w.db.drop_database().await;
}

/// Who may do what, the input checks, an exit case HR opened meanwhile, and another company.
#[tokio::test]
async fn refusals_an_open_case_at_approval_and_isolation() {
    let w = world().await;
    switch_on(&w).await;
    // No employee file: nothing to resign from.
    let unlinked = ask(&w, &w.unlinked, day(2026, 12, 31)).await.unwrap_err();
    assert_eq!(unlinked.code, ErrorCode::ValidationFailed);
    assert_eq!(codes(&unlinked), one("employee_id", "NOT_LINKED"));
    let past = ask(&w, &w.staff, day(2026, 12, 10)).await.unwrap_err();
    assert_eq!(codes(&past), one("last_working_day", "IN_THE_PAST"));
    let silent = ResignationRequestInput {
        last_working_day: day(2026, 12, 31),
        reason_code: ResignationReason::Other,
        reason_note: None,
    };
    let no_note = resignations::create(&w.eos, &caller(&w.staff), &meta(), &silent)
        .await
        .unwrap_err();
    assert_eq!(codes(&no_note), one("reason_note", "REQUIRED"));
    assert_eq!(count(&w, REQUESTS).await, 0);

    // HR opens an exit case of its own while the request waits: the approval opens no second one.
    let created = ask(&w, &w.staff, day(2026, 12, 31)).await.unwrap();
    let by_hr = eos::exit_cases::create(
        &w.eos,
        &caller(&w.hr),
        &meta(),
        &ExitCaseInput {
            employee_id: w.staff_employee,
            initiated_by: ExitInitiatedBy::Employer,
            legal_reason: ExitLegalReason::EmployerWithNotice,
            notice_date: day(2026, 12, 1),
            last_working_day: day(2026, 12, 31),
            internal_reason: None,
            rehire_eligible: None,
            resignation_submitted_on: None,
            deferred_until: None,
            deferral_reason: None,
            objection_heard_on: None,
            consent_on: None,
            art87_case: None,
            art87_date: None,
            notice_days: None,
            takeover_employee_id: None,
            access_ends: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(by_hr.resignation_request_id, None);
    answer(&w, created.approval_request_id.unwrap(), Decision::Approve).await;
    let approved = hr_reads(&w, created.id).await;
    assert_eq!(approved.status, ResignationStatus::Approved);
    assert_eq!(approved.exit_case_id, None);
    assert_eq!(
        approved.case_problem,
        Some(ResignationCaseProblem::OpenCase)
    );
    assert_eq!(count(&w, CASES).await, 1);
    let page = PageRequest::new(None, None).unwrap();
    let cases = eos::exit_list::list(&w.eos, &caller(&w.hr), &ExitCaseFilter::default(), &page)
        .await
        .unwrap();
    assert_eq!(cases.items[0].id, by_hr.id);
    assert_eq!(cases.items[0].resignation_request_id, None);
    // d876-2: HR's own case carries the approved resignation now: it goes only with a recorded withdrawal.
    let refused = cancel_case(&w, &by_hr, ExitCancelReason::EnteredInError, None)
        .await
        .unwrap_err();
    assert_eq!(
        codes(&refused),
        one("reason", "RESIGNATION_APPROVED_NEEDS_CASE")
    );
    cancel_case(
        &w,
        &by_hr,
        ExitCancelReason::Withdrawn,
        Some("Synthetic why"),
    )
    .await
    .unwrap();
    assert!(
        hr_reads(&w, created.id)
            .await
            .withdrawal_recorded_on
            .is_some()
    );

    // Reading the company's requests needs `eos.exit.read`: not an HR officer, not the employee.
    for who in [&w.officer, &w.staff] {
        let list = resignations::list(&w.eos, &caller(who), ResignationFilter::default(), &page)
            .await
            .unwrap_err();
        assert_eq!(list.code, ErrorCode::Forbidden);
        let get = resignations::get(&w.eos, &caller(who), created.id)
            .await
            .unwrap_err();
        assert_eq!(get.code, ErrorCode::Forbidden);
    }
    // Another company sees none of it.
    let foreign = resignations::get(&w.eos, &caller(&w.stranger), created.id)
        .await
        .unwrap_err();
    assert_eq!(foreign.code, ErrorCode::NotFound);
    let theirs = resignations::list(
        &w.eos,
        &caller(&w.stranger),
        ResignationFilter::default(),
        &page,
    )
    .await
    .unwrap();
    assert!(theirs.items.is_empty());
    let all = resignations::list(
        &w.eos,
        &caller(&w.owner),
        ResignationFilter::default(),
        &page,
    )
    .await
    .unwrap();
    assert_eq!(all.items.len(), 1);
    w.db.drop_database().await;
}

/// Each employee reads and withdraws only his own request. Another company neither sees nor moves a
/// request: not through the api, and not by a decision event that carries the ids. A decision that
/// names another approval request moves nothing. A request sent back for changes opens no case and
/// still waits, so he can take it back.
#[tokio::test]
async fn only_ones_own_request_and_a_returned_one_still_waits() {
    let w = world().await;
    switch_on(&w).await;
    let created = ask(&w, &w.staff, day(2026, 12, 31)).await.unwrap();
    let approval = created.approval_request_id.unwrap();

    // The second employee sees nothing of the first; after asking, exactly his own.
    let before = resignations::mine(&w.eos, &caller(&w.other)).await.unwrap();
    assert!(before.available);
    assert!(before.items.is_empty());
    let theirs = ask(&w, &w.other, day(2026, 12, 20)).await.unwrap();
    assert_eq!(theirs.employee_id, w.other_employee);
    let after = resignations::mine(&w.eos, &caller(&w.other)).await.unwrap();
    assert_eq!(
        after.items.iter().map(|r| r.id).collect::<Vec<_>>(),
        [theirs.id]
    );
    let mine = resignations::mine(&w.eos, &caller(&w.staff)).await.unwrap();
    assert_eq!(
        mine.items.iter().map(|r| r.id).collect::<Vec<_>>(),
        [created.id]
    );
    // A colleague, HR and the owner cannot withdraw it for him.
    for who in [&w.other, &w.hr, &w.owner, &w.unlinked] {
        let refused = resignations::withdraw(&w.eos, &caller(who), &meta(), created.id)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::NotFound);
    }

    // Another company: its employee (with a file) and its HR admin find nothing and move nothing.
    let foreign = resignations::mine(&w.eos, &caller(&w.foreign_staff))
        .await
        .unwrap();
    assert!(!foreign.available);
    assert!(foreign.items.is_empty());
    for who in [&w.foreign_staff, &w.stranger] {
        let refused = resignations::withdraw(&w.eos, &caller(who), &meta(), created.id)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::NotFound);
    }
    // A decision event in the other company's outbox that names this company's ids.
    forge_approval(&w, &w.elsewhere, approval, created.id).await;
    // A decision in the right company that names another approval request.
    forge_approval(
        &w,
        &w.tenant,
        theirs.approval_request_id.unwrap(),
        created.id,
    )
    .await;
    drain(&w).await;
    assert_eq!(
        hr_reads(&w, created.id).await.status,
        ResignationStatus::Pending
    );
    assert_eq!(
        hr_reads(&w, theirs.id).await.status,
        ResignationStatus::Pending
    );
    assert_eq!(count(&w, CASES).await, 0);
    assert_eq!(count_in(&w, &w.elsewhere, CASES).await, 0);
    assert_eq!(count_in(&w, &w.elsewhere, REQUESTS).await, 0);
    assert_eq!(
        approval_status(&w, approval).await,
        RequestStatus::InApproval
    );

    // Sent back for changes: no case, the request still waits and he may take it back.
    answer(&w, approval, Decision::Return).await;
    assert_eq!(approval_status(&w, approval).await, RequestStatus::Returned);
    let returned = hr_reads(&w, created.id).await;
    assert_eq!(returned.status, ResignationStatus::Pending);
    assert_eq!(returned.exit_case_id, None);
    assert_eq!(count(&w, CASES).await, 0);
    let withdrawn = resignations::withdraw(&w.eos, &caller(&w.staff), &meta(), created.id)
        .await
        .unwrap();
    assert_eq!(withdrawn.status, ResignationStatus::Withdrawn);
    assert_eq!(
        approval_status(&w, approval).await,
        RequestStatus::Cancelled
    );
    drain(&w).await;
    assert_eq!(count(&w, CASES).await, 0);
    // The colleague's request was not touched by any of it.
    assert_eq!(
        hr_reads(&w, theirs.id).await.status,
        ResignationStatus::Pending
    );
    w.db.drop_database().await;
}

/// The reason he gives never chooses the path: a chain of the kind cannot ask about it (nor about
/// the note), while the notice figures can be asked. Nothing is saved by a refused chain.
#[tokio::test]
async fn a_chain_condition_on_the_reason_is_refused() {
    let w = world().await;
    let request_type = type_id(&w).await;
    let chain = |condition: serde_json::Value| ChainInput {
        after_actions: None,
        name: "Company chain".to_owned(),
        priority: 0,
        condition: Some(condition),
        steps: eos::approval_type().default_steps,
        active: true,
    };
    let engine = &w.eos.approvals;
    for condition in [
        json!({"field": "request.reason_code", "op": "eq", "value": "PERSONAL"}),
        json!({"field": "request.reason_code", "op": "is_set"}),
        json!({"field": "request.reason_note", "op": "is_set"}),
    ] {
        let refused = approvals::config::create_chain(
            engine,
            &caller(&w.hr),
            &meta(),
            request_type,
            &chain(condition),
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code, ErrorCode::ValidationFailed);
        assert_eq!(codes(&refused), one("condition.field", "UNKNOWN_FACT"));
    }
    let nested = json!({"all": [
        {"field": "request.notice_shortfall_days", "op": "gt", "value": 0},
        {"field": "request.reason_code", "op": "in", "value": ["OTHER"]},
    ]});
    let refused = approvals::config::create_chain(
        engine,
        &caller(&w.hr),
        &meta(),
        request_type,
        &chain(nested),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&refused),
        one("condition.all[1].field", "UNKNOWN_FACT")
    );
    let chains = "SELECT count(*) FROM approval_chains WHERE tenant_id = $1";
    assert_eq!(count(&w, chains).await, 0);
    // A fact the request does carry can be asked.
    approvals::config::create_chain(
        engine,
        &caller(&w.hr),
        &meta(),
        request_type,
        &chain(json!({"field": "request.notice_shortfall_days", "op": "gt", "value": 0})),
    )
    .await
    .unwrap();
    assert_eq!(count(&w, chains).await, 1);
    w.db.drop_database().await;
}

/// s938-3, s876-6: an employee who became inactive sends no returned request again and is not finally approved;
/// refusing and withdrawing still work. A returned request whose last working day has passed is not sent again.
#[tokio::test]
async fn an_employee_who_became_inactive_is_not_approved_and_sends_nothing_again() {
    let w = world().await;
    switch_on(&w).await;
    let engine = &w.eos.approvals;
    // Returned while he is active: he may send it again, until the last working day has passed.
    let first = ask(&w, &w.staff, day(2026, 12, 31)).await.unwrap();
    let approval = first.approval_request_id.unwrap();
    decide(&w, approval, Decision::Return).await.unwrap();
    let offered = async || {
        approvals::requests::get(engine, &caller(&w.staff), approval)
            .await
            .unwrap()
            .can_resubmit
    };
    assert!(offered().await);
    let later = Eos::new(
        w.db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 1, 1, 9, 0, 0).unwrap(),
        )),
    );
    let late = send_again(&w, &later.approvals, approval)
        .await
        .unwrap_err();
    assert_eq!(late.code, ErrorCode::Conflict);
    assert_eq!(codes(&late), one("last_working_day", "IN_THE_PAST"));
    // Nor once he is inactive; he can still withdraw it.
    let second = ask(&w, &w.other, day(2026, 12, 31)).await.unwrap();
    deactivate(&w, w.staff_employee).await;
    let refused = send_again(&w, engine, approval).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(codes(&refused), one("employee_id", "INACTIVE"));
    assert!(!offered().await);
    let withdrawn = resignations::withdraw(&w.eos, &caller(&w.staff), &meta(), first.id)
        .await
        .unwrap();
    assert_eq!(withdrawn.status, ResignationStatus::Withdrawn);

    // One that waits when he becomes inactive: no final approval, but it can be refused.
    deactivate(&w, w.other_employee).await;
    let waiting = second.approval_request_id.unwrap();
    let refused = decide(&w, waiting, Decision::Approve).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(codes(&refused), one("employee_id", "INACTIVE"));
    assert_eq!(
        approval_status(&w, waiting).await,
        RequestStatus::InApproval
    );
    decide(&w, waiting, Decision::Reject).await.unwrap();
    drain(&w).await;
    assert_eq!(
        hr_reads(&w, second.id).await.status,
        ResignationStatus::Rejected
    );
    assert_eq!(count(&w, CASES).await, 0);
    w.db.drop_database().await;
}

/// s876-1, s876-8: the reason is read by whoever is a step of the request's own path (a later step too) and by
/// holders of `eos.exit.read`; `approvals.request.read` alone opens neither page.
#[tokio::test]
async fn the_reason_is_read_by_the_path_and_by_exit_readers_only() {
    let w = world().await;
    set_type(&w, true, true).await;
    let person = |member: Uuid| -> approvals::chain::StepSpec {
        serde_json::from_value(
            json!({"actor": "PERSON", "membership_id": member, "sla_days": 2,
            "on_timeout": "ESCALATE"}),
        )
        .unwrap()
    };
    let mut steps = eos::approval_type().default_steps;
    steps.push(person(w.other.membership_id));
    approvals::config::create_chain(
        &w.eos.approvals,
        &caller(&w.hr),
        &meta(),
        type_id(&w).await,
        &ChainInput {
            after_actions: None,
            name: "Company chain".to_owned(),
            priority: 0,
            condition: None,
            steps,
            active: true,
        },
    )
    .await
    .unwrap();
    let created = ask(&w, &w.staff, day(2026, 12, 31)).await.unwrap();
    let approval = created.approval_request_id.unwrap();
    let engine = &w.eos.approvals;
    // The second step reads both pages before his turn; HR by his right; the approver of the first step.
    for who in [&w.other, &w.hr, &w.owner] {
        let read = resignations::get(&w.eos, &caller(who), created.id)
            .await
            .unwrap();
        assert_eq!(read.reason_code, ResignationReason::Other);
        assert_eq!(read.reason_note.as_deref(), Some(NOTE));
        assert_eq!(read.open_days, Some(0));
        let page = approvals::requests::get(engine, &caller(who), approval)
            .await
            .unwrap();
        assert!(page.request.facts.get("reason_code").is_none());
    }
    // An HR officer reads approval requests, but is no step here: neither page. Nor a colleague.
    for who in [&w.officer, &w.unlinked] {
        let refused = resignations::get(&w.eos, &caller(who), created.id)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Forbidden);
        let refused = approvals::requests::get(engine, &caller(who), approval)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Forbidden);
    }
    // The employee opens his own approval request as before.
    approvals::requests::get(engine, &caller(&w.staff), approval)
        .await
        .unwrap();
    w.db.drop_database().await;
}

/// d876-1, d876-2: the open days grow while nobody decides and nothing is accepted by them; the case of an
/// approved resignation goes only as WITHDRAWN with a reason, also after the 7 days, and the record says who
/// and when.
#[tokio::test]
async fn an_accepted_resignation_keeps_its_case_until_a_withdrawal_is_recorded() {
    let w = world().await;
    switch_on(&w).await;
    let created = ask(&w, &w.staff, day(2027, 3, 1)).await.unwrap();
    let later = Eos::new(
        w.db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 1, 20, 9, 0, 0).unwrap(),
        )),
    );
    let waiting = resignations::get(&later, &caller(&w.hr), created.id)
        .await
        .unwrap();
    assert_eq!(waiting.status, ResignationStatus::Pending);
    assert_eq!(waiting.open_days, Some(40));
    assert_eq!(waiting.accepted_on, None);

    answer(&w, created.approval_request_id.unwrap(), Decision::Approve).await;
    let case_id = hr_reads(&w, created.id).await.exit_case_id.unwrap();
    let case = eos::exit_cases::get(&w.eos, &caller(&w.hr), case_id)
        .await
        .unwrap();
    for reason in [
        ExitCancelReason::DecidedOtherwise,
        ExitCancelReason::EnteredInError,
    ] {
        let refused = cancel_case(&w, &case, reason, Some("Synthetic why"))
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert_eq!(
            codes(&refused),
            one("reason", "RESIGNATION_APPROVED_NEEDS_CASE")
        );
    }
    let silent = cancel_case(&w, &case, ExitCancelReason::Withdrawn, Some("  "))
        .await
        .unwrap_err();
    assert_eq!(codes(&silent), one("note", "REQUIRED"));
    assert_eq!(count(&w, CASES).await, 1);

    let input = ExitCancelInput {
        version: case.version,
        reason: ExitCancelReason::Withdrawn,
        note: Some("Synthetic why".to_owned()),
    };
    let cancelled = eos::exit_cases::cancel(&later, &caller(&w.hr), &meta(), case_id, &input)
        .await
        .unwrap();
    assert_eq!(cancelled.status, ExitCaseStatus::Cancelled);
    assert_eq!(cancelled.cancel_note.as_deref(), Some("Synthetic why"));
    assert!(cancelled.cancelled_at.is_some());
    assert_eq!(
        cancelled.events.last().unwrap().actor_membership_id,
        Some(w.hr.membership_id)
    );
    let after = hr_reads(&w, created.id).await;
    assert_eq!(after.status, ResignationStatus::Approved);
    assert_eq!(after.accepted_on, Some(day(2026, 12, 11)));
    assert!(after.withdrawal_recorded_on.is_some());
    w.db.drop_database().await;
}
