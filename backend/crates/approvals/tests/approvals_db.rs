//! Spec approvals-engine §12 against a real database (synthetic data only): chain selection,
//! decisions, self-approval, HR_ADMIN fallback, return + resubmit, delegation window, timeouts with a
//! fake clock, history per request and per actor, the outbox event, and the schema guards.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use access::testing::{member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess, Subject};
use approvals::bulk::{
    BulkDecision, BulkDecisionInput, BulkDecisionRequest, BulkDecisionResult, BulkOutcome,
    BulkRefusal,
};
use approvals::chain::{IfNoActor, OnTimeout, StepActor, StepSpec};
use approvals::condition::Facts;
use approvals::config::{ChainInput, RequestTypeInput, SubmitMode};
use approvals::delegations::DelegationInput;
use approvals::org::{OrgDirectory, OrgFuture};
use approvals::requests::{
    ActedAs, CancelInput, Decision, DecisionInput, HistoryEvent, MyRequestsFilter, RequestState,
    RequestStatus, ResubmitInput, SubmitInput,
};
use approvals::timeout::TimeoutOutcome;
use approvals::{Approvals, MembershipDirectory};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeDelta, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use serde_json::json;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    alerts::PERMISSIONS,
    approvals::PERMISSIONS,
]);
static ACCESS: RoleAccess = RoleAccess;

/// An org directory with a manager chain per subject (membership = subject).
#[derive(Default)]
struct FakeOrg {
    managers: HashMap<Uuid, Vec<Uuid>>,
}

impl OrgDirectory for FakeOrg {
    fn subject_of_membership<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        membership_id: Uuid,
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(async move { Ok(Some(membership_id)) })
    }

    fn subject<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        subject_ref: Uuid,
    ) -> OrgFuture<'a, Option<Subject>> {
        let managers = self.managers.get(&subject_ref).cloned().unwrap_or_default();
        Box::pin(async move {
            Ok(Some(Subject {
                membership_id: Some(subject_ref),
                legal_entity_id: None,
                org_units: Vec::new(),
                managers,
            }))
        })
    }

    fn head<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _of: approvals::HeadOf,
        _subject_ref: Uuid,
        _excluded: &'a [Uuid],
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(async { Ok(None) })
    }

    fn facts<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _subject_ref: Uuid,
        _today: NaiveDate,
    ) -> OrgFuture<'a, Facts> {
        Box::pin(async {
            Ok(json!({"contract_type": "FIXED"})
                .as_object()
                .cloned()
                .unwrap())
        })
    }
}

/// A request for oneself about a new record.
fn new_request(code: &str, facts: serde_json::Value) -> SubmitInput {
    SubmitInput {
        request_type_code: code.into(),
        subject_ref: None,
        entity_ref: Some(Uuid::now_v7()),
        facts: Some(facts),
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    clock: Arc<FakeClock>,
    owner: Principal,
    hr: Principal,
    manager: Principal,
    manager2: Principal,
    employee: Principal,
    other: Principal,
    /// The employee's manager line, direct manager first (default: manager, manager2).
    line: Vec<Uuid>,
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let make = |role| member_with_role(db.migrator(), db.app_user(), tenant, role);
        let owner = make(DefaultRole::Owner).await;
        let hr = make(DefaultRole::HrAdmin).await;
        let manager = make(DefaultRole::Manager).await;
        let manager2 = make(DefaultRole::Manager).await;
        let employee = make(DefaultRole::Employee).await;
        let other = make(DefaultRole::Employee).await;
        let start = Utc.with_ymd_and_hms(2026, 12, 13, 6, 0, 0).unwrap();
        World {
            db,
            tenant,
            clock: Arc::new(FakeClock::new(start)),
            owner,
            hr,
            manager,
            manager2,
            line: vec![manager.membership_id, manager2.membership_id],
            employee,
            other,
        }
    }

    fn engine(&self) -> Approvals {
        let mut org = FakeOrg::default();
        org.managers
            .insert(self.employee.membership_id, self.line.clone());
        Approvals::new(
            self.db.app_user().clone(),
            Arc::new(org),
            self.clock.clone(),
        )
    }

    fn caller(&self, principal: Principal) -> Caller<'static> {
        Caller {
            principal,
            access: &ACCESS,
        }
    }

    /// A module's request type `code` with the given chains (priority, condition, steps).
    async fn request_type(
        &self,
        code: &str,
        chains: Vec<(i32, Option<serde_json::Value>, Vec<StepSpec>)>,
    ) -> Uuid {
        self.request_type_of(Some("leave"), code, chains).await
    }

    /// [`Self::request_type`] of `module`; none = company-defined.
    async fn request_type_of(
        &self,
        module: Option<&str>,
        code: &str,
        chains: Vec<(i32, Option<serde_json::Value>, Vec<StepSpec>)>,
    ) -> Uuid {
        let engine = self.engine();
        let hr = self.caller(self.hr);
        // A kind nobody may switch on yet (s938-1) is made switched off; the fixture switches it on.
        let held = approvals::kinds::NOT_READY_KINDS.contains(&code);
        let created = approvals::config::create_type(
            &engine,
            &hr,
            &RequestMeta::default(),
            &RequestTypeInput {
                code: Some(code.into()),
                name_ar: "طلب تجريبي".into(),
                name_en: "Synthetic request".into(),
                module: module.map(Into::into),
                enabled: Some(!held),
                submit_mode: Some(SubmitMode::Both),
                ..RequestTypeInput::default()
            },
        )
        .await
        .unwrap();
        if held {
            let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
            sqlx::query(
                "UPDATE approval_request_types SET enabled = true WHERE tenant_id = $1 AND id = $2",
            )
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(created.id)
            .execute(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
        for (priority, condition, steps) in chains {
            approvals::config::create_chain(
                &engine,
                &hr,
                &RequestMeta::default(),
                created.id,
                &ChainInput {
                    after_actions: None,
                    name: format!("chain {priority}"),
                    priority,
                    condition,
                    steps,
                    active: true,
                },
            )
            .await
            .unwrap();
        }
        created.id
    }

    /// As the owning module does it: in the module's own transaction.
    async fn submit(
        &self,
        by: Principal,
        code: &str,
        facts: serde_json::Value,
    ) -> Result<approvals::requests::ApprovalRequest, AppError> {
        self.submit_with(&self.engine(), by, &new_request(code, facts))
            .await
    }

    async fn submit_with(
        &self,
        engine: &Approvals,
        by: Principal,
        input: &SubmitInput,
    ) -> Result<approvals::requests::ApprovalRequest, AppError> {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await?;
        let meta = RequestMeta::default();
        let request =
            approvals::requests::submit_in(engine, &mut tx, &self.caller(by), &meta, input).await?;
        tx.commit().await?;
        Ok(request)
    }

    /// As a person does it through the API.
    async fn submit_by_hand(
        &self,
        by: Principal,
        input: &SubmitInput,
    ) -> Result<approvals::requests::ApprovalRequest, AppError> {
        approvals::requests::submit(
            &self.engine(),
            &self.caller(by),
            &RequestMeta::default(),
            input,
        )
        .await
    }

    async fn decide(
        &self,
        by: Principal,
        id: Uuid,
        decision: Decision,
        activation: i32,
    ) -> Result<approvals::requests::ApprovalRequest, AppError> {
        approvals::requests::decide(
            &self.engine(),
            &self.caller(by),
            &RequestMeta::default(),
            id,
            &DecisionInput {
                decision,
                activation,
                comment: Some("synthetic comment".into()),
            },
        )
        .await
    }

    async fn timeout(&self, id: Uuid, activation: i32) -> TimeoutOutcome {
        let mut tx = self
            .db
            .app_worker()
            .begin_tenant(&self.tenant)
            .await
            .unwrap();
        let outcome = approvals::timeout::handle(&self.engine(), &mut tx, id, activation)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        outcome
    }

    async fn history(&self, id: Uuid) -> Vec<approvals::requests::HistoryEntry> {
        approvals::requests::get(&self.engine(), &self.caller(self.hr), id)
            .await
            .unwrap()
            .history
    }

    async fn outbox(&self, event_type: &str) -> Vec<serde_json::Value> {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let rows: Vec<serde_json::Value> = sqlx::query_scalar(
            "SELECT payload FROM outbox_events WHERE tenant_id = $1 AND event_type = $2",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(event_type)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows
    }

    /// The notification kinds of one member, oldest first (T-0130).
    async fn notifications(&self, who: Principal) -> Vec<String> {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT kind FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2 \
             ORDER BY created_at, id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(who.membership_id)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows
    }
}

fn step(actor: StepActor, sla_days: u16, on_timeout: OnTimeout) -> StepSpec {
    StepSpec {
        actor,
        membership_id: None,
        role_code: None,
        manager_level: None,
        sla_days,
        on_timeout,
        if_no_actor: None,
        reassign_to_membership_id: None,
    }
}

fn manager_step(level: u8, sla_days: u16, on_timeout: OnTimeout) -> StepSpec {
    StepSpec {
        manager_level: Some(level),
        ..step(StepActor::DirectManager, sla_days, on_timeout)
    }
}

fn role_step(code: &str) -> StepSpec {
    StepSpec {
        role_code: Some(code.into()),
        ..step(StepActor::Role, 0, OnTimeout::Escalate)
    }
}

fn person_step(membership: Uuid, sla_days: u16, on_timeout: OnTimeout) -> StepSpec {
    StepSpec {
        membership_id: Some(membership),
        ..step(StepActor::Person, sla_days, on_timeout)
    }
}

fn events(history: &[approvals::requests::HistoryEntry]) -> Vec<HistoryEvent> {
    history.iter().map(|entry| entry.event).collect()
}

#[tokio::test]
async fn chain_selection_by_priority_condition_and_fallback() {
    let w = World::new().await;
    let big = json!({"field": "request.principal", "op": "gte", "value": 1_000_000});
    let contract = json!({"field": "employee.contract_type", "op": "eq", "value": "INDEFINITE"});
    w.request_type_of(
        Some("loans"),
        "loan",
        vec![
            (0, None, vec![role_step("hr_admin")]),
            (
                10,
                Some(big),
                vec![
                    manager_step(1, 0, OnTimeout::Escalate),
                    role_step("hr_admin"),
                ],
            ),
            (20, Some(contract), vec![role_step("owner")]),
        ],
    )
    .await;
    // Big amount → priority 10 (the priority-20 chain needs an INDEFINITE contract; his is FIXED).
    let big = w
        .submit(w.employee, "loan", json!({"principal": 5_000_000}))
        .await
        .unwrap();
    assert_eq!(big.assignee_membership_id, Some(w.manager.membership_id));
    // Small amount → the fallback (no condition).
    let small = w
        .submit(w.employee, "loan", json!({"principal": 1}))
        .await
        .unwrap();
    assert_eq!(small.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_ne!(small.chain_id, big.chain_id);

    // No fallback and no match → 422, nothing written.
    w.request_type_of(
        Some("letters"),
        "letter",
        vec![(
            5,
            Some(json!({"field": "request.language", "op": "eq", "value": "x"})),
            vec![role_step("hr_admin")],
        )],
    )
    .await;
    let error = w
        .submit(w.employee, "letter", json!({"language": "y"}))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details[0].code, "NO_MATCHING_CHAIN");
}

#[tokio::test]
async fn approve_through_every_step_emits_request_approved_in_the_outbox() {
    let w = World::new().await;
    w.request_type(
        "leave",
        vec![(
            0,
            None,
            vec![
                manager_step(1, 0, OnTimeout::Escalate),
                role_step("hr_admin"),
            ],
        )],
    )
    .await;
    let request = w
        .submit(w.employee, "leave", json!({"days": 3}))
        .await
        .unwrap();
    assert_eq!(request.status, RequestStatus::InApproval);
    assert_eq!(request.current_step, Some(1));
    // T-0130: the step-1 assignee is told; nobody else (the requester never).
    assert_eq!(w.notifications(w.manager).await, ["APPROVAL_WAITING"]);
    assert!(w.notifications(w.hr).await.is_empty());
    assert!(w.notifications(w.employee).await.is_empty());
    // Nobody but the assignee decides step 1: another employee and HR get 403.
    for outsider in [w.other, w.hr] {
        let error = w
            .decide(outsider, request.id, Decision::Approve, request.activation)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    // A stale activation is a 409.
    let stale = w
        .decide(
            w.manager,
            request.id,
            Decision::Approve,
            request.activation + 5,
        )
        .await
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    let step2 = w
        .decide(w.manager, request.id, Decision::Approve, request.activation)
        .await
        .unwrap();
    assert_eq!(step2.current_step, Some(2));
    assert_eq!(step2.assignee_role_code.as_deref(), Some("hr_admin"));
    assert!(w.outbox("request.approved").await.is_empty());
    let done = w
        .decide(w.hr, request.id, Decision::Approve, step2.activation)
        .await
        .unwrap();
    assert_eq!(done.status, RequestStatus::Approved);
    assert_eq!(done.current_step, None);
    // T-0130: the hr_admin role pool (company-wide) was told of step 2; the requester of the outcome.
    assert_eq!(w.notifications(w.hr).await, ["APPROVAL_WAITING"]);
    assert_eq!(w.notifications(w.employee).await, ["REQUEST_APPROVED"]);
    assert!(w.notifications(w.other).await.is_empty());
    let events_out = w.outbox("request.approved").await;
    assert_eq!(events_out.len(), 1);
    assert_eq!(events_out[0]["request_id"], json!(request.id));
    assert_eq!(events_out[0]["module"], json!("leave"));
    // A decided request cannot be decided again.
    let again = w
        .decide(w.hr, request.id, Decision::Approve, done.activation)
        .await
        .unwrap_err();
    assert_eq!(again.code, ErrorCode::Forbidden);
    assert_eq!(
        events(&w.history(request.id).await),
        [
            HistoryEvent::Submit,
            HistoryEvent::Approve,
            HistoryEvent::Approve
        ]
    );
}

#[tokio::test]
async fn self_approval_is_impossible_and_a_missing_actor_falls_back_to_hr_admin() {
    let w = World::new().await;
    // Step 1 names the requester himself; step 2 asks for a manager the HR member does not have.
    w.request_type(
        "expense",
        vec![(
            0,
            None,
            vec![
                person_step(w.hr.membership_id, 0, OnTimeout::Escalate),
                manager_step(1, 0, OnTimeout::Escalate),
            ],
        )],
    )
    .await;
    let request = w.submit(w.hr, "expense", json!({})).await.unwrap();
    // Self actor → fallback. The requester is the only HR admin, so HR_ADMIN has no eligible
    // member and the step goes to OWNER; the requester can never decide it.
    assert_eq!(request.assignee_role_code.as_deref(), Some("owner"));
    let error = w
        .decide(w.hr, request.id, Decision::Approve, request.activation)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let step2 = w
        .decide(w.owner, request.id, Decision::Approve, request.activation)
        .await
        .unwrap();
    // Step 2 (the HR member's manager): none → fallback again, still never the requester.
    assert_eq!(step2.assignee_role_code.as_deref(), Some("owner"));
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.hr), request.id)
        .await
        .unwrap();
    assert_eq!(detail.history[1].event, HistoryEvent::Escalate);
    assert_eq!(detail.history[1].reason.as_deref(), Some("self_actor"));

    // A request by the employee: missing manager (MembershipDirectory has none) → HR_ADMIN.
    let plain = Approvals::new(
        w.db.app_user().clone(),
        Arc::new(MembershipDirectory),
        w.clock.clone(),
    );
    w.request_type(
        "permit",
        vec![(0, None, vec![manager_step(2, 0, OnTimeout::Escalate)])],
    )
    .await;
    let permit = SubmitInput {
        request_type_code: "permit".into(),
        subject_ref: None,
        entity_ref: None,
        facts: None,
    };
    let submitted = w.submit_with(&plain, w.employee, &permit).await.unwrap();
    assert_eq!(submitted.assignee_role_code.as_deref(), Some("hr_admin"));
    let decided = approvals::requests::decide(
        &plain,
        &w.caller(w.hr),
        &RequestMeta::default(),
        submitted.id,
        &DecisionInput {
            decision: Decision::Approve,
            activation: submitted.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(decided.status, RequestStatus::Approved);
}

/// T-0209: another part of the page of a request (what its approval opens) has the readers of the request,
/// and is told what the page withholds from each of them (q1168-1).
#[tokio::test]
async fn a_reader_of_a_request_is_told_no_more_than_its_page_tells_him() {
    let w = World::new().await;
    w.request_type(
        "permit",
        vec![(0, None, vec![manager_step(1, 0, OnTimeout::Escalate)])],
    )
    .await;
    let id = w.submit(w.employee, "permit", json!({})).await.unwrap().id;
    let reader = async |who, id| {
        approvals::requests::reader_of(&w.engine(), &w.caller(who), id)
            .await
            .map_err(|error| error.code)
    };
    for who in [w.owner, w.hr, w.manager, w.employee, w.manager2, w.other] {
        let opened = approvals::requests::get(&w.engine(), &w.caller(who), id)
            .await
            .map(|detail| detail.request.status)
            .map_err(|error| error.code);
        assert_eq!(reader(who, id).await.map(|told| told.status), opened);
    }
    for who in [w.employee, w.manager, w.hr] {
        let told = reader(who, id).await.unwrap();
        assert_eq!(told.status, RequestStatus::InApproval);
        assert!(told.sees_answers && !told.facts_hidden);
    }
    assert_eq!(reader(w.other, id).await, Err(ErrorCode::Forbidden));
    let unknown = reader(w.hr, Uuid::now_v7()).await;
    assert_eq!(unknown, Err(ErrorCode::NotFound));

    // HR sends one about him: he may open it, not read what it says.
    let about_him = SubmitInput {
        subject_ref: Some(w.employee.membership_id),
        ..new_request("permit", json!({}))
    };
    let about_him = w
        .submit_with(&w.engine(), w.hr, &about_him)
        .await
        .unwrap()
        .id;
    let told = reader(w.employee, about_him).await.unwrap();
    assert_eq!(told.status, RequestStatus::InApproval);
    assert!(!told.sees_answers);
    assert!(reader(w.hr, about_him).await.unwrap().sees_answers);

    // q1168-6: an amount is withheld from whoever reads requests without the right to loans, and from
    // nobody who is part of this one.
    let steps = vec![manager_step(1, 0, OnTimeout::Escalate)];
    w.request_type_of(Some("loans"), "loan", vec![(0, None, steps)])
        .await;
    let loan = json!({"principal": 500_000});
    let loan = w.submit(w.employee, "loan", loan).await.unwrap().id;
    for (who, hidden) in [(w.hr, true), (w.manager, false), (w.employee, false)] {
        assert_eq!(reader(who, loan).await.unwrap().facts_hidden, hidden);
        let page = approvals::requests::get(&w.engine(), &w.caller(who), loan)
            .await
            .unwrap();
        assert_eq!(page.facts_withheld, hidden);
    }
}

#[tokio::test]
async fn returned_request_resubmits_into_a_new_round_and_keeps_history() {
    let w = World::new().await;
    // Company-defined: what it says is typed by the requester, so he may correct it, and the path
    // follows the corrected facts.
    let long = json!({"field": "request.days", "op": "gte", "value": 10});
    w.request_type_of(
        None,
        "parking",
        vec![
            (0, None, vec![manager_step(1, 0, OnTimeout::Escalate)]),
            (
                10,
                Some(long),
                vec![manager_step(1, 0, OnTimeout::Escalate)],
            ),
        ],
    )
    .await;
    let request = w
        .submit_by_hand(w.employee, &new_request("parking", json!({"days": 10})))
        .await
        .unwrap();
    let returned = w
        .decide(w.manager, request.id, Decision::Return, request.activation)
        .await
        .unwrap();
    assert_eq!(returned.status, RequestStatus::Returned);
    // Only the requester resubmits.
    let input = ResubmitInput {
        facts: Some(json!({"days": 4})),
        comment: Some("fixed".into()),
        answers: None,
    };
    let error = approvals::requests::resubmit(
        &w.engine(),
        &w.caller(w.other),
        &RequestMeta::default(),
        request.id,
        &input,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let again = approvals::requests::resubmit(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        request.id,
        &input,
    )
    .await
    .unwrap();
    assert_eq!((again.status, again.round), (RequestStatus::InApproval, 2));
    assert_eq!(again.facts, json!({"days": 4}));
    assert_ne!(again.chain_id, request.chain_id);
    let approved = w
        .decide(w.manager, request.id, Decision::Approve, again.activation)
        .await
        .unwrap();
    assert_eq!(approved.status, RequestStatus::Approved);
    let history = w.history(request.id).await;
    assert_eq!(
        events(&history),
        [
            HistoryEvent::Submit,
            HistoryEvent::Return,
            HistoryEvent::Resubmit,
            HistoryEvent::Approve
        ]
    );
    assert_eq!(
        history.iter().map(|h| h.round).collect::<Vec<_>>(),
        [1, 1, 2, 2]
    );
}

/// What each built-in type's module sends (owning module, facts) and the fact its path depends on.
fn builtin_facts(code: &str) -> (&'static str, serde_json::Value, &'static str) {
    match code {
        "leave" => (
            "leave",
            json!({"leave_type_code": "annual", "days": 20}),
            "days",
        ),
        "leave_change" => (
            "leave_change",
            json!({"leave_request_id": Uuid::now_v7(), "kind": "EXTEND", "leave_type_code": "annual", "days": 3,
                "start_date": "2026-12-01", "end_date_before": "2026-12-10", "end_date_after": "2026-12-13",
                "pay_may_differ": false}),
            "days",
        ),
        "attendance_correction" => ("time", json!({"work_date": "2026-12-01"}), "work_date"),
        "short_absence" => (
            "time",
            json!({"work_date": "2026-12-01", "from_time": "08:00", "to_time": "10:00", "minutes": 120,
                "month_minutes": 120}),
            "minutes",
        ),
        "overtime_request" => (
            "time",
            json!({"work_date": "2026-12-01", "minutes": 180, "worked_minutes": 120}),
            "minutes",
        ),
        "flight_ticket" => (
            "payroll",
            json!({"ticket_year": 2026, "ticket_count": 3, "family_members": 2, "hire_date": "2024-01-01",
                "ticket_paid_this_year": false}),
            "ticket_count",
        ),
        "business_trip" => (
            "payroll",
            json!({"city": "Synthetic city", "first_day": "2026-12-01", "last_day": "2026-12-03", "days": 3,
                "allowances": "ACCOMMODATION,FOOD"}),
            "days",
        ),
        "time.device_binding" => (
            "time",
            json!({"platform": "ANDROID", "label": "Synthetic phone"}),
            "platform",
        ),
        "attendance_review" => (
            "time",
            json!({"month": "2026-11", "employee_count": 3}),
            "employee_count",
        ),
        "letter" => (
            "letters",
            json!({"letter_type": "SALARY_TRANSFER", "language": "AR"}),
            "letter_type",
        ),
        "discipline_penalty" => (
            "discipline",
            json!({"violation_code": "V01", "occurrence": 2, "penalty_kind": "DEDUCTION", "deduction_amount": 50_000}),
            "deduction_amount",
        ),
        "violation_report" => (
            "discipline",
            json!({"violation_code": "V01", "severity": "HIGH"}),
            "violation_code",
        ),
        "custody_request" => (
            "custody",
            json!({"kind": "ISSUE", "category": "LAPTOP"}),
            "category",
        ),
        "loan" => (
            "loans",
            json!({"kind": "LOAN", "principal": 5_000_000, "installment_count": 10, "first_month": "2027-01", "warnings": "MAX_AMOUNT"}),
            "principal",
        ),
        "loan_change" => (
            "loans",
            json!({"kind": "RESCHEDULE", "loan_id": Uuid::now_v7(), "from_month": "2027-04", "last_month": "2027-05",
                "installment_count": 2, "monthly_amount": 150_000}),
            "kind",
        ),
        "eos_settlement" => (
            "eos",
            json!({"termination_type": "RESIGNATION", "service_days": 2_000, "net_amount": 9_000_000}),
            "net_amount",
        ),
        "payroll_run" => (
            "payroll",
            json!({"month": "2026-11", "employee_count": 3, "net_total": 9_000_000}),
            "net_total",
        ),
        "resignation" => (
            "exit",
            json!({"last_working_day": "2027-01-31", "notice_required_days": 30,
                "notice_given_days": 21, "notice_shortfall_days": 9}),
            "notice_shortfall_days",
        ),
        other => panic!("new built-in type {other}: add the facts its module sends"),
    }
}

/// T-0188: built-in requests start from their module. For EVERY built-in type, and for any other type
/// a module owns, the API's submit refuses and writes nothing, for oneself and on behalf; the
/// module's own submit works, and so does a company-defined type by hand.
#[tokio::test]
async fn a_builtin_request_starts_only_from_its_module() {
    let w = World::new().await;
    let step = || vec![(0, None, vec![role_step("owner")])];
    let mut types = vec![("leave.other", "leave", json!({"days": 1}))];
    for code in approvals::kinds::codes() {
        let (module, facts, _) = builtin_facts(code);
        types.push((*code, module, facts));
    }
    for (code, module, facts) in &types {
        w.request_type_of(Some(*module), code, step()).await;
        let for_himself = new_request(code, facts.clone());
        let mut on_behalf = for_himself.clone();
        on_behalf.subject_ref = Some(w.employee.membership_id);
        let mut bare = for_himself.clone();
        (bare.entity_ref, bare.facts) = (None, None);
        for (by, input) in [
            (w.employee, &for_himself),
            (w.hr, &on_behalf),
            (w.employee, &bare),
        ] {
            let refused = w.submit_by_hand(by, input).await.unwrap_err();
            assert_eq!(refused.code, ErrorCode::ValidationFailed, "{code}");
            assert_eq!(refused.details.len(), 1, "{code}");
            assert_eq!(refused.details[0].field, "request_type_code", "{code}");
            assert_eq!(refused.details[0].code, "STARTS_IN_MODULE", "{code}");
        }
    }
    let count = || async {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM approval_requests WHERE tenant_id = $1")
            .bind(w.tenant.tenant_id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    assert_eq!(count().await, 0);
    for (code, _, facts) in &types {
        let request = w.submit(w.employee, code, facts.clone()).await.unwrap();
        assert_eq!(&request.facts, facts, "{code}");
    }
    w.request_type_of(None, "parking", step()).await;
    let parking = new_request("parking", json!({"days": 2}));
    let by_hand = w.submit_by_hand(w.employee, &parking).await.unwrap();
    assert_eq!(by_hand.status, RequestStatus::InApproval);
    assert_eq!(count().await, i64::try_from(types.len()).unwrap() + 1);
}

/// The types whose returned request is never sent again: the module sends a new one (T-0185, T-0244 S6).
const SENT_FROM_RECORD: [&str; 2] = ["payroll_run", "attendance_review"];

/// T-0186: for EVERY built-in type the facts stay those of the record, and the path is chosen from
/// them, whatever the resubmit carries; the request goes on as usual. A payroll run and the review of an
/// attendance sheet are not resubmitted at all (T-0185, T-0244 S6).
#[tokio::test]
async fn a_resubmitted_builtin_request_keeps_the_facts_of_its_record() {
    let w = World::new().await;
    for code in approvals::kinds::codes() {
        let (module, facts, key) = builtin_facts(code);
        // The true value goes to the owner, any other one to HR.
        let exact = json!({"field": format!("request.{key}"), "op": "eq", "value": facts[key]});
        w.request_type_of(
            Some(module),
            code,
            vec![
                (0, None, vec![role_step("hr_admin")]),
                (10, Some(exact), vec![role_step("owner")]),
            ],
        )
        .await;
        let mut request = w.submit(w.employee, code, facts.clone()).await.unwrap();
        assert_eq!(
            request.assignee_role_code.as_deref(),
            Some("owner"),
            "{code}"
        );
        let chain = request.chain_id;

        let other_value = if facts[key].is_string() {
            json!("OTHER")
        } else {
            json!(1)
        };
        let mut typed = facts.clone();
        typed[key] = other_value;
        typed["amount"] = json!(1);
        // Nothing typed, the same facts, other facts, no facts at all.
        for input in [None, Some(facts.clone()), Some(typed), Some(json!({}))] {
            w.decide(w.owner, request.id, Decision::Return, request.activation)
                .await
                .unwrap();
            let sent = approvals::requests::resubmit(
                &w.engine(),
                &w.caller(w.employee),
                &RequestMeta::default(),
                request.id,
                &ResubmitInput {
                    facts: input.clone(),
                    comment: None,
                    answers: None,
                },
            )
            .await;
            if SENT_FROM_RECORD.contains(code) {
                assert_eq!(sent.unwrap_err().details[0].code, "SENT_FROM_RECORD");
                break;
            }
            let again = sent.unwrap();
            assert_eq!(again.facts, facts, "{code} {input:?}");
            assert_eq!(again.chain_id, chain, "{code} {input:?}");
            assert_eq!(again.assignee_role_code.as_deref(), Some("owner"), "{code}");
            assert_eq!(again.round, request.round + 1, "{code}");
            request = again;
        }
        if !SENT_FROM_RECORD.contains(code) {
            let done = w
                .decide(w.owner, request.id, Decision::Approve, request.activation)
                .await
                .unwrap();
            assert_eq!(done.status, RequestStatus::Approved, "{code}");
        }
    }
}

#[tokio::test]
async fn delegation_honours_its_date_window_and_records_on_behalf_of() {
    let w = World::new().await;
    w.request_type(
        "leave",
        vec![(0, None, vec![manager_step(1, 0, OnTimeout::Escalate)])],
    )
    .await;
    let request = w.submit(w.employee, "leave", json!({})).await.unwrap();
    let w = &w;
    let delegate = |starts: (i32, u32, u32), ends: (i32, u32, u32)| async move {
        let input = DelegationInput {
            from_membership_id: None,
            to_membership_id: w.other.membership_id,
            request_type_id: None,
            starts_on: CivilDate::from_ymd(starts.0, starts.1, starts.2).unwrap(),
            ends_on: CivilDate::from_ymd(ends.0, ends.1, ends.2).unwrap(),
        };
        approvals::delegations::create(
            &w.engine(),
            &w.caller(w.manager),
            &RequestMeta::default(),
            &input,
        )
        .await
    };
    // Today (Saudi) is 2026-12-13. A window that ended yesterday does not count.
    delegate((2026, 12, 1), (2026, 12, 12)).await.unwrap();
    let error = w
        .decide(w.other, request.id, Decision::Approve, request.activation)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // A window covering today does; the manager keeps his own authority too.
    let current = delegate((2026, 12, 13), (2026, 12, 20)).await.unwrap();
    let inbox = approvals::requests::inbox(
        &w.engine(),
        &w.caller(w.other),
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(inbox.items.len(), 1);
    let approved = w
        .decide(w.other, request.id, Decision::Approve, request.activation)
        .await
        .unwrap();
    assert_eq!(approved.status, RequestStatus::Approved);
    let history = w.history(request.id).await;
    assert_eq!(history[1].actor_membership_id, Some(w.other.membership_id));
    assert_eq!(
        history[1].on_behalf_of_membership_id,
        Some(w.manager.membership_id)
    );
    assert_eq!(
        (history[0].acted_as, history[1].acted_as),
        (ActedAs::Own, ActedAs::Delegate)
    );
    // Revoked → gone; revoking twice → 409; nobody else may revoke it.
    let stranger = approvals::delegations::revoke(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        current.id,
    )
    .await
    .unwrap_err();
    assert_eq!(stranger.code, ErrorCode::Forbidden);
    approvals::delegations::revoke(
        &w.engine(),
        &w.caller(w.manager),
        &RequestMeta::default(),
        current.id,
    )
    .await
    .unwrap();
    let twice = approvals::delegations::revoke(
        &w.engine(),
        &w.caller(w.manager),
        &RequestMeta::default(),
        current.id,
    )
    .await
    .unwrap_err();
    assert_eq!(twice.code, ErrorCode::Conflict);
}

#[tokio::test]
async fn timeouts_skip_escalate_and_delegate_on_the_fake_clock() {
    let w = World::new().await;
    w.request_type(
        "skip",
        vec![(
            0,
            None,
            vec![
                manager_step(1, 2, OnTimeout::AutoSkip),
                role_step("hr_admin"),
            ],
        )],
    )
    .await;
    w.request_type(
        "escalate",
        vec![(0, None, vec![manager_step(1, 1, OnTimeout::Escalate)])],
    )
    .await;
    w.request_type(
        "delegate",
        vec![(0, None, vec![manager_step(1, 1, OnTimeout::Delegate)])],
    )
    .await;

    // AUTO_SKIP: not due yet → ignored; due → SKIP by the system and step 2 is active.
    let skip = w.submit(w.employee, "skip", json!({})).await.unwrap();
    assert!(skip.step_due_at.is_some());
    assert_eq!(
        w.timeout(skip.id, skip.activation).await,
        TimeoutOutcome::Ignored
    );
    w.clock.advance(TimeDelta::days(2));
    assert_eq!(
        w.timeout(skip.id, skip.activation).await,
        TimeoutOutcome::Skipped
    );
    // The same job again (or a late one) does nothing: the activation moved on.
    assert_eq!(
        w.timeout(skip.id, skip.activation).await,
        TimeoutOutcome::Ignored
    );
    let history = w.history(skip.id).await;
    assert_eq!(history[1].event, HistoryEvent::Skip);
    assert_eq!(history[1].actor_membership_id, None);

    // ESCALATE: direct manager → the next manager up the chain → HR_ADMIN → OWNER → stays.
    let up = w.submit(w.employee, "escalate", json!({})).await.unwrap();
    w.clock.advance(TimeDelta::days(1));
    assert_eq!(
        w.timeout(up.id, up.activation).await,
        TimeoutOutcome::Escalated
    );
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.hr), up.id)
        .await
        .unwrap();
    assert_eq!(
        detail.request.assignee_membership_id,
        Some(w.manager2.membership_id)
    );
    w.clock.advance(TimeDelta::days(1));
    assert_eq!(
        w.timeout(up.id, detail.request.activation).await,
        TimeoutOutcome::Escalated
    );
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.hr), up.id)
        .await
        .unwrap();
    assert_eq!(
        detail.request.assignee_role_code.as_deref(),
        Some("hr_admin")
    );
    w.clock.advance(TimeDelta::days(1));
    assert_eq!(
        w.timeout(up.id, detail.request.activation).await,
        TimeoutOutcome::Escalated
    );
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.hr), up.id)
        .await
        .unwrap();
    assert_eq!(detail.request.assignee_role_code.as_deref(), Some("owner"));
    w.clock.advance(TimeDelta::days(1));
    assert_eq!(
        w.timeout(up.id, detail.request.activation).await,
        TimeoutOutcome::Unchanged
    );
    let owner_done = w
        .decide(w.owner, up.id, Decision::Reject, detail.request.activation)
        .await
        .unwrap();
    assert_eq!(owner_done.status, RequestStatus::Rejected);
    assert_eq!(w.outbox("request.rejected").await.len(), 1);

    // DELEGATE: the assignee's active delegate takes the step.
    approvals::delegations::create(
        &w.engine(),
        &w.caller(w.manager),
        &RequestMeta::default(),
        &DelegationInput {
            from_membership_id: None,
            to_membership_id: w.other.membership_id,
            request_type_id: None,
            starts_on: CivilDate::from_ymd(2026, 12, 1).unwrap(),
            ends_on: CivilDate::from_ymd(2026, 12, 31).unwrap(),
        },
    )
    .await
    .unwrap();
    let handed = w.submit(w.employee, "delegate", json!({})).await.unwrap();
    w.clock.advance(TimeDelta::days(1));
    assert_eq!(
        w.timeout(handed.id, handed.activation).await,
        TimeoutOutcome::Delegated
    );
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.hr), handed.id)
        .await
        .unwrap();
    assert_eq!(
        detail.request.assignee_membership_id,
        Some(w.other.membership_id)
    );
    assert_eq!(detail.history.last().unwrap().event, HistoryEvent::Delegate);
}

#[tokio::test]
async fn history_per_actor_cancel_and_permissions() {
    let w = World::new().await;
    w.request_type(
        "leave",
        vec![(0, None, vec![manager_step(1, 0, OnTimeout::Escalate)])],
    )
    .await;
    let first = w.submit(w.employee, "leave", json!({})).await.unwrap();
    let second = w.submit(w.employee, "leave", json!({})).await.unwrap();
    w.decide(w.manager, first.id, Decision::Approve, first.activation)
        .await
        .unwrap();
    w.decide(w.manager, second.id, Decision::Reject, second.activation)
        .await
        .unwrap();
    let page = PageRequest::new(Some(1), None).unwrap();
    let mine =
        approvals::requests::history_by_actor(&w.engine(), &w.caller(w.manager), None, &page)
            .await
            .unwrap();
    assert_eq!(mine.items.len(), 1);
    assert!(mine.page.has_more());
    let next = PageRequest::new(Some(10), mine.page.next_cursor().map(str::to_owned)).unwrap();
    let rest =
        approvals::requests::history_by_actor(&w.engine(), &w.caller(w.manager), None, &next)
            .await
            .unwrap();
    assert_eq!(rest.items.len(), 1);
    // Someone else's history: HR yes, an employee no.
    let all = PageRequest::new(None, None).unwrap();
    let by_hr = approvals::requests::history_by_actor(
        &w.engine(),
        &w.caller(w.hr),
        Some(w.manager.membership_id),
        &all,
    )
    .await
    .unwrap();
    assert_eq!(by_hr.items.len(), 2);
    let denied = approvals::requests::history_by_actor(
        &w.engine(),
        &w.caller(w.other),
        Some(w.manager.membership_id),
        &all,
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    // An outsider cannot read a request; the requester cancels his own; a third party cannot.
    let third = w.submit(w.employee, "leave", json!({})).await.unwrap();
    let hidden = approvals::requests::get(&w.engine(), &w.caller(w.other), third.id)
        .await
        .unwrap_err();
    assert_eq!(hidden.code, ErrorCode::Forbidden);
    let cancel = CancelInput { comment: None };
    let stranger = approvals::requests::cancel(
        &w.engine(),
        &w.caller(w.other),
        &RequestMeta::default(),
        third.id,
        &cancel,
    )
    .await
    .unwrap_err();
    assert_eq!(stranger.code, ErrorCode::Forbidden);
    let cancelled = approvals::requests::cancel(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        third.id,
        &cancel,
    )
    .await
    .unwrap();
    assert_eq!(cancelled.status, RequestStatus::Cancelled);
    assert_eq!(w.outbox("request.cancelled").await.len(), 1);
    // Configuration needs approvals.type.manage.
    let error = approvals::config::create_type(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        &RequestTypeInput {
            code: Some("x".into()),
            name_ar: "س".into(),
            name_en: "x".into(),
            module: None,
            enabled: Some(true),
            submit_mode: Some(SubmitMode::OwnSelf),
            ..RequestTypeInput::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // An employee can see the request types (any scope).
    let types = approvals::config::list_types(&w.engine(), &w.caller(w.employee))
        .await
        .unwrap();
    assert_eq!(types.items.len(), 1);
}

#[tokio::test]
async fn history_is_append_only_and_a_terminal_status_never_changes() {
    let w = World::new().await;
    w.request_type(
        "leave",
        vec![(0, None, vec![manager_step(1, 0, OnTimeout::Escalate)])],
    )
    .await;
    let request = w.submit(w.employee, "leave", json!({})).await.unwrap();
    w.decide(w.manager, request.id, Decision::Approve, request.activation)
        .await
        .unwrap();
    for database in [w.db.app_user(), w.db.app_worker()] {
        for statement in [
            "UPDATE approval_history SET comment = 'changed' WHERE tenant_id = $1",
            "DELETE FROM approval_history WHERE tenant_id = $1",
            "UPDATE approval_requests SET status = 'IN_APPROVAL', current_step = 1, assignee_role_code = 'owner' WHERE tenant_id = $1",
            "DELETE FROM approval_requests WHERE tenant_id = $1",
        ] {
            let mut tx = database.begin_tenant(&w.tenant).await.unwrap();
            let result = sqlx::query(statement)
                .bind(w.tenant.tenant_id.as_uuid())
                .execute(&mut *tx)
                .await;
            assert!(result.is_err(), "{statement}");
        }
    }
}

/// A step the system decides (T-0236).
fn system_step(actor: StepActor) -> StepSpec {
    step(actor, 0, OnTimeout::Escalate)
}

#[tokio::test]
async fn manager_levels_up_to_five_and_a_missing_level_falls_back() {
    let mut w = World::new().await;
    let mut people = vec![w.manager, w.manager2];
    for _ in 0..3 {
        people.push(
            member_with_role(
                w.db.migrator(),
                w.db.app_user(),
                w.tenant,
                DefaultRole::Manager,
            )
            .await,
        );
    }
    w.line = people.iter().map(|p| p.membership_id).collect();
    w.request_type(
        "up",
        vec![(
            0,
            None,
            (1..=5)
                .map(|level| manager_step(level, 0, OnTimeout::Escalate))
                .collect(),
        )],
    )
    .await;
    // Each step goes one level higher up the employee's line.
    let mut request = w.submit(w.employee, "up", json!({})).await.unwrap();
    for (index, who) in people.iter().enumerate() {
        let level = i32::try_from(index).unwrap() + 1;
        assert_eq!(request.current_step, Some(level));
        assert_eq!(
            request.assignee_membership_id,
            Some(who.membership_id),
            "level {level}"
        );
        request = w
            .decide(*who, request.id, Decision::Approve, request.activation)
            .await
            .unwrap();
    }
    assert_eq!(request.status, RequestStatus::Approved);

    // A line of two: level 4 is missing → HR admin, with the reason in the history.
    w.line.truncate(2);
    w.request_type(
        "short",
        vec![(0, None, vec![manager_step(4, 0, OnTimeout::Escalate)])],
    )
    .await;
    let held = w.submit(w.employee, "short", json!({})).await.unwrap();
    assert_eq!(held.assignee_role_code.as_deref(), Some("hr_admin"));
    let history = w.history(held.id).await;
    assert_eq!(history[1].event, HistoryEvent::Escalate);
    assert_eq!(history[1].reason.as_deref(), Some("no_actor"));
    // The same missing level with SKIP is passed over; the next step takes the request.
    let skipped = StepSpec {
        if_no_actor: Some(IfNoActor::Skip),
        ..manager_step(5, 0, OnTimeout::Escalate)
    };
    w.request_type(
        "skip_up",
        vec![(
            0,
            None,
            vec![skipped, manager_step(2, 0, OnTimeout::Escalate)],
        )],
    )
    .await;
    let passed = w.submit(w.employee, "skip_up", json!({})).await.unwrap();
    assert_eq!(passed.current_step, Some(2));
    assert_eq!(
        passed.assignee_membership_id,
        Some(w.manager2.membership_id)
    );
    let history = w.history(passed.id).await;
    assert_eq!(events(&history), [HistoryEvent::Submit, HistoryEvent::Skip]);
    assert_eq!(history[1].reason.as_deref(), Some("no_actor"));
}

#[tokio::test]
async fn the_system_approves_or_rejects_a_step_by_itself() {
    let w = World::new().await;
    // AUTO_APPROVE between two people: the path goes on to the next step by itself.
    w.request_type(
        "middle",
        vec![(
            0,
            None,
            vec![
                manager_step(1, 0, OnTimeout::Escalate),
                system_step(StepActor::AutoApprove),
                role_step("hr_admin"),
            ],
        )],
    )
    .await;
    let request = w.submit(w.employee, "middle", json!({})).await.unwrap();
    assert_eq!(request.current_step, Some(1));
    let third = w
        .decide(w.manager, request.id, Decision::Approve, request.activation)
        .await
        .unwrap();
    assert_eq!(third.current_step, Some(3));
    assert_eq!(third.assignee_role_code.as_deref(), Some("hr_admin"));
    let history = w.history(request.id).await;
    assert_eq!(
        events(&history),
        [
            HistoryEvent::Submit,
            HistoryEvent::Approve,
            HistoryEvent::Approve
        ]
    );
    assert_eq!(history[2].step, Some(2));
    assert_eq!(history[2].actor_membership_id, None);
    assert_eq!(history[2].reason.as_deref(), Some("auto_approved"));
    assert_eq!(
        (history[1].acted_as, history[2].acted_as),
        (ActedAs::Own, ActedAs::System)
    );

    // A path of the system alone: approved at submit, with its event and the requester's notice.
    w.request_type(
        "instant",
        vec![(0, None, vec![system_step(StepActor::AutoApprove)])],
    )
    .await;
    let instant = w.submit(w.employee, "instant", json!({})).await.unwrap();
    assert_eq!(instant.status, RequestStatus::Approved);
    assert_eq!(instant.current_step, None);
    assert_eq!(instant.assignee_role_code, None);
    let approved = w.outbox("request.approved").await;
    assert_eq!(approved.len(), 1);
    assert_eq!(approved[0]["request_id"], json!(instant.id));
    assert_eq!(
        events(&w.history(instant.id).await),
        [HistoryEvent::Submit, HistoryEvent::Approve]
    );
    assert!(
        w.notifications(w.employee)
            .await
            .contains(&"REQUEST_APPROVED".to_owned())
    );

    // AUTO_REJECT after a manager: he approves, the system rejects, later steps never run.
    w.request_type(
        "refuse",
        vec![(
            0,
            None,
            vec![
                manager_step(1, 0, OnTimeout::Escalate),
                system_step(StepActor::AutoReject),
                role_step("hr_admin"),
            ],
        )],
    )
    .await;
    let refused = w.submit(w.employee, "refuse", json!({})).await.unwrap();
    let refused = w
        .decide(w.manager, refused.id, Decision::Approve, refused.activation)
        .await
        .unwrap();
    assert_eq!(refused.status, RequestStatus::Rejected);
    assert_eq!(w.outbox("request.rejected").await.len(), 1);
    let history = w.history(refused.id).await;
    assert_eq!(
        events(&history),
        [
            HistoryEvent::Submit,
            HistoryEvent::Approve,
            HistoryEvent::Reject
        ]
    );
    assert_eq!(history[2].reason.as_deref(), Some("auto_rejected"));
    assert_eq!(history[2].actor_membership_id, None);

    // With a condition: big amounts are refused at once, the rest goes to the manager.
    let big = json!({"field": "request.amount_halalas", "op": "gte", "value": 1_000_000});
    w.request_type(
        "capped",
        vec![
            (0, None, vec![manager_step(1, 0, OnTimeout::Escalate)]),
            (10, Some(big), vec![system_step(StepActor::AutoReject)]),
        ],
    )
    .await;
    let over = w
        .submit(w.employee, "capped", json!({"amount_halalas": 5_000_000}))
        .await
        .unwrap();
    assert_eq!(over.status, RequestStatus::Rejected);
    let under = w
        .submit(w.employee, "capped", json!({"amount_halalas": 1}))
        .await
        .unwrap();
    assert_eq!(under.status, RequestStatus::InApproval);
    assert_eq!(under.assignee_membership_id, Some(w.manager.membership_id));

    // Auto-skip after N days through the timeout: the next person holds it, and the system approves after him.
    w.request_type(
        "late",
        vec![(
            0,
            None,
            vec![
                manager_step(1, 3, OnTimeout::AutoSkip),
                manager_step(2, 0, OnTimeout::Escalate),
                system_step(StepActor::AutoApprove),
            ],
        )],
    )
    .await;
    let late = w.submit(w.employee, "late", json!({})).await.unwrap();
    w.clock.advance(TimeDelta::days(3));
    assert_eq!(
        w.timeout(late.id, late.activation).await,
        TimeoutOutcome::Skipped
    );
    let waits = approvals::requests::get(&w.engine(), &w.caller(w.hr), late.id)
        .await
        .unwrap()
        .request;
    assert_eq!(waits.assignee_membership_id, Some(w.manager2.membership_id));
    w.decide(w.manager2, late.id, Decision::Approve, waits.activation)
        .await
        .unwrap();
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.hr), late.id)
        .await
        .unwrap();
    assert_eq!(detail.request.status, RequestStatus::Approved);
    assert_eq!(
        events(&detail.history),
        [
            HistoryEvent::Submit,
            HistoryEvent::Skip,
            HistoryEvent::Approve,
            HistoryEvent::Approve
        ]
    );
}

#[tokio::test]
async fn a_resubmitted_request_takes_the_automatic_path_its_new_facts_choose() {
    let w = World::new().await;
    let long = json!({"field": "request.days", "op": "gte", "value": 30});
    w.request_type_of(
        None,
        "parcel",
        vec![
            (0, None, vec![manager_step(1, 0, OnTimeout::Escalate)]),
            (10, Some(long), vec![system_step(StepActor::AutoReject)]),
        ],
    )
    .await;
    let request = w
        .submit_by_hand(w.employee, &new_request("parcel", json!({"days": 5})))
        .await
        .unwrap();
    w.decide(w.manager, request.id, Decision::Return, request.activation)
        .await
        .unwrap();
    let again = approvals::requests::resubmit(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        request.id,
        &ResubmitInput {
            facts: Some(json!({"days": 40})),
            comment: None,
            answers: None,
        },
    )
    .await
    .unwrap();
    assert_eq!((again.status, again.round), (RequestStatus::Rejected, 2));
    assert_eq!(
        events(&w.history(request.id).await),
        [
            HistoryEvent::Submit,
            HistoryEvent::Return,
            HistoryEvent::Resubmit,
            HistoryEvent::Reject
        ]
    );
}

/// Refuses every approval of the type `guarded`, as a module's rule would.
struct RefuseApproval;

impl approvals::DecideGuard for RefuseApproval {
    fn check<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            if attempt.request_type_code == "guarded" && attempt.decision == Decision::Approve {
                return Err(AppError {
                    code: ErrorCode::Conflict,
                    message: "Not now.".to_owned(),
                    details: Vec::new(),
                });
            }
            Ok(())
        })
    }
}

#[tokio::test]
async fn the_system_never_approves_money_or_past_a_module_rule() {
    let w = World::new().await;
    // Money: a path that lets the system approve a step is refused when it is saved.
    let loan = w.request_type_of(Some("loans"), "loan", Vec::new()).await;
    let error = approvals::config::create_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        loan,
        &ChainInput {
            after_actions: None,
            name: "system".into(),
            priority: 0,
            condition: None,
            steps: vec![system_step(StepActor::AutoApprove)],
            active: true,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details[0].field, "steps[0].actor");
    assert_eq!(error.details[0].code, "NOT_ALLOWED_FOR_MONEY");
    // Rejecting by the system moves no money: allowed.
    approvals::config::create_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        loan,
        &ChainInput {
            after_actions: None,
            name: "refuse".into(),
            priority: 5,
            condition: None,
            steps: vec![system_step(StepActor::AutoReject)],
            active: true,
        },
    )
    .await
    .unwrap();
    // A stored path that still says so (written around the rule): a person decides, never the
    // system, and nothing is approved.
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE approval_chains SET steps = $2 WHERE tenant_id = $1 AND request_type_id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(json!([{"actor": "AUTO_APPROVE", "sla_days": 0, "on_timeout": "ESCALATE"}]))
    .bind(loan)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let held = w.submit(w.employee, "loan", json!({})).await.unwrap();
    assert_eq!(held.status, RequestStatus::InApproval);
    assert_eq!(held.assignee_role_code.as_deref(), Some("hr_admin"));
    let history = w.history(held.id).await;
    assert_eq!(
        events(&history),
        [HistoryEvent::Submit, HistoryEvent::Escalate]
    );
    assert_eq!(history[1].reason.as_deref(), Some("auto_held"));
    assert!(w.outbox("request.approved").await.is_empty());

    // A module's rule refuses the approval now: the step waits for HR admin instead.
    w.request_type(
        "guarded",
        vec![(0, None, vec![system_step(StepActor::AutoApprove)])],
    )
    .await;
    let guarded = w.engine().with_decide_guard(Arc::new(RefuseApproval));
    let waiting = w
        .submit_with(&guarded, w.employee, &new_request("guarded", json!({})))
        .await
        .unwrap();
    assert_eq!(waiting.status, RequestStatus::InApproval);
    assert_eq!(waiting.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_eq!(
        w.history(waiting.id).await[1].reason.as_deref(),
        Some("auto_held")
    );
    assert!(w.outbox("request.approved").await.is_empty());
}

/// A module's rule that cannot answer: its database read fails (s567-1).
struct BrokenGuard;

impl approvals::DecideGuard for BrokenGuard {
    fn check<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            if attempt.request_type_code.starts_with("broken") {
                return Err(AppError::internal());
            }
            Ok(())
        })
    }
}

impl World {
    /// [`Self::timeout`] on `engine`, returning the error instead of unwrapping it.
    async fn timeout_with(
        &self,
        engine: &Approvals,
        id: Uuid,
        activation: i32,
    ) -> Result<TimeoutOutcome, AppError> {
        let mut tx = self.db.app_worker().begin_tenant(&self.tenant).await?;
        let outcome = approvals::timeout::handle(engine, &mut tx, id, activation).await?;
        tx.commit().await?;
        Ok(outcome)
    }

    /// Rows of `audit_events` of this tenant with this action, read as the table owner.
    async fn audit_rows(&self, action: &str) -> i64 {
        let mut tx = self.db.migrator().begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(self.tenant.tenant_id.as_uuid().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = $2",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(action)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    }

    /// Writes `steps` into every path of a type, around the save checks (a path stored before a rule).
    async fn store_steps(&self, type_id: Uuid, steps: serde_json::Value) {
        let mut tx = self.db.migrator().begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(self.tenant.tenant_id.as_uuid().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE approval_chains SET steps = $2 WHERE tenant_id = $1 AND request_type_id = $3",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(steps)
        .bind(type_id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn a_timeout_skip_passes_the_module_rules_and_never_approves_money() {
    let w = World::new().await;
    // The first of two steps skips after 2 days, but the module's rule refuses the approval now: HR
    // admin holds the step, nothing is passed, an audit row tells why.
    let skip_then_hr = || {
        vec![(
            0,
            None,
            vec![
                manager_step(1, 2, OnTimeout::AutoSkip),
                role_step("hr_admin"),
            ],
        )]
    };
    w.request_type("guarded", skip_then_hr()).await;
    let guarded = w.engine().with_decide_guard(Arc::new(RefuseApproval));
    let request = w
        .submit_with(&guarded, w.employee, &new_request("guarded", json!({})))
        .await
        .unwrap();
    w.clock.advance(TimeDelta::days(2));
    assert_eq!(
        w.timeout_with(&guarded, request.id, request.activation)
            .await
            .unwrap(),
        TimeoutOutcome::Held
    );
    let detail = approvals::requests::get(&guarded, &w.caller(w.hr), request.id)
        .await
        .unwrap();
    assert_eq!(detail.request.status, RequestStatus::InApproval);
    assert_eq!(detail.request.current_step, Some(1));
    assert_eq!(
        detail.request.assignee_role_code.as_deref(),
        Some("hr_admin")
    );
    let last = detail.history.last().unwrap();
    assert_eq!(last.event, HistoryEvent::Escalate);
    assert_eq!(last.reason.as_deref(), Some("auto_held"));
    assert_eq!(last.actor_membership_id, None);
    assert!(w.outbox("request.approved").await.is_empty());
    assert_eq!(w.audit_rows("approvals.request.timeout_rule_held").await, 1);
    // The timeout runs again from now: the rule is asked again (still refusing: held again).
    assert!(detail.request.step_due_at.is_some());
    w.clock.advance(TimeDelta::days(2));
    assert_eq!(
        w.timeout_with(&guarded, request.id, detail.request.activation)
            .await
            .unwrap(),
        TimeoutOutcome::Held
    );
    // Without the refusing rule the same step is skipped; a person decides the last one.
    let free = w.submit(w.employee, "guarded", json!({})).await.unwrap();
    w.clock.advance(TimeDelta::days(2));
    assert_eq!(
        w.timeout(free.id, free.activation).await,
        TimeoutOutcome::Skipped
    );
    let free = approvals::requests::get(&w.engine(), &w.caller(w.hr), free.id)
        .await
        .unwrap()
        .request;
    assert_eq!(free.status, RequestStatus::InApproval);
    assert_eq!(free.current_step, Some(2));
    assert!(w.outbox("request.approved").await.is_empty());

    // s567-1: a rule that FAILS (its database read) is not a refusal: the error goes back (the job
    // retries), nothing is written, nobody is handed the step.
    w.request_type("broken", skip_then_hr()).await;
    let broken = w.engine().with_decide_guard(Arc::new(BrokenGuard));
    let failing = w
        .submit_with(&broken, w.employee, &new_request("broken", json!({})))
        .await
        .unwrap();
    w.clock.advance(TimeDelta::days(2));
    let error = w
        .timeout_with(&broken, failing.id, failing.activation)
        .await
        .unwrap_err();
    assert!(error.is_server_error());
    let still = approvals::requests::get(&w.engine(), &w.caller(w.hr), failing.id)
        .await
        .unwrap();
    assert_eq!(
        still.request.assignee_membership_id,
        Some(w.manager.membership_id)
    );
    assert_eq!(still.request.activation, failing.activation);
    // The same at submit onto an automatic step: the submit fails, no request is held for HR.
    w.request_type(
        "broken_auto",
        vec![(0, None, vec![system_step(StepActor::AutoApprove)])],
    )
    .await;
    let error = w
        .submit_with(&broken, w.employee, &new_request("broken_auto", json!({})))
        .await
        .unwrap_err();
    assert!(error.is_server_error());

    // Money: a stored path that skips (written around the save rule) is never passed by the clock,
    // neither on its last step nor before, whatever the module's rules say: it escalates.
    let loan = w
        .request_type_of(
            Some("loans"),
            "loan",
            vec![(0, None, vec![manager_step(1, 2, OnTimeout::Escalate)])],
        )
        .await;
    let skips = json!({"actor": "DIRECT_MANAGER", "manager_level": 1, "sla_days": 2, "on_timeout": "AUTO_SKIP"});
    let hr =
        json!({"actor": "ROLE", "role_code": "hr_admin", "sla_days": 0, "on_timeout": "ESCALATE"});
    for stored in [json!([skips]), json!([skips, hr])] {
        w.store_steps(loan, stored).await;
        let money = w.submit(w.employee, "loan", json!({})).await.unwrap();
        w.clock.advance(TimeDelta::days(2));
        assert_eq!(
            w.timeout(money.id, money.activation).await,
            TimeoutOutcome::Escalated
        );
        let after = approvals::requests::get(&w.engine(), &w.caller(w.hr), money.id)
            .await
            .unwrap()
            .request;
        assert_eq!(after.status, RequestStatus::InApproval);
        assert_eq!(after.current_step, Some(1));
    }
    assert!(w.outbox("request.approved").await.is_empty());
    assert_eq!(w.audit_rows("approvals.request.timeout_held").await, 2);
}

/// T-0236: on no type does silence pass the last step, which would approve the request.
#[tokio::test]
async fn silence_never_passes_the_last_step() {
    let w = World::new().await;
    let kind = w
        .request_type(
            "plain",
            vec![(0, None, vec![manager_step(1, 2, OnTimeout::Escalate)])],
        )
        .await;
    for (on_timeout, stored) in [
        (OnTimeout::AutoSkip, "AUTO_SKIP"),
        (OnTimeout::AutoApprove, "AUTO_APPROVE"),
    ] {
        let error = approvals::config::create_chain(
            &w.engine(),
            &w.caller(w.hr),
            &RequestMeta::default(),
            kind,
            &ChainInput {
                after_actions: None,
                name: "silent".into(),
                priority: 7,
                condition: None,
                steps: vec![
                    manager_step(1, 2, on_timeout),
                    manager_step(2, 2, on_timeout),
                ],
                active: true,
            },
        )
        .await
        .unwrap_err();
        // The first step may be passed, the last one not.
        assert_eq!(error.details.len(), 1);
        assert_eq!(error.details[0].field, "steps[1].on_timeout");
        assert_eq!(error.details[0].code, "NOT_ON_LAST_STEP");
        // Stored before the rule: it goes up the line.
        w.store_steps(
            kind,
            json!([{"actor": "DIRECT_MANAGER", "manager_level": 1, "sla_days": 2, "on_timeout": stored}]),
        )
        .await;
        let waiting = w.submit(w.employee, "plain", json!({})).await.unwrap();
        w.clock.advance(TimeDelta::days(2));
        assert_eq!(
            w.timeout(waiting.id, waiting.activation).await,
            TimeoutOutcome::Escalated,
            "{stored}"
        );
        let after = approvals::requests::get(&w.engine(), &w.caller(w.hr), waiting.id)
            .await
            .unwrap()
            .request;
        assert_eq!(after.status, RequestStatus::InApproval, "{stored}");
        assert_eq!(after.assignee_membership_id, Some(w.manager2.membership_id));
    }
    assert!(w.outbox("request.approved").await.is_empty());
    assert_eq!(w.audit_rows("approvals.request.timeout_held").await, 2);
}

/// q1157-1: with only automatic steps behind it, a step is the last that a person decides, so silence does not pass it: neither
/// on save, nor on a stored path, nor when the people of the later steps are missing.
#[tokio::test]
async fn silence_never_leaves_a_request_to_automatic_steps() {
    let w = World::new().await;
    let silent = || manager_step(1, 2, OnTimeout::AutoSkip);
    let missing = StepSpec {
        if_no_actor: Some(IfNoActor::Skip),
        ..person_step(w.other.membership_id, 0, OnTimeout::Escalate)
    };
    let approve = || system_step(StepActor::AutoApprove);
    let kind = w
        .request_type("plain", vec![(0, None, vec![silent(), missing, approve()])])
        .await;
    let error = approvals::config::create_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        kind,
        &ChainInput {
            after_actions: None,
            name: "silent".into(),
            priority: 7,
            condition: None,
            steps: vec![silent(), approve()],
            active: true,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.details.len(), 1);
    assert_eq!(error.details[0].field, "steps[0].on_timeout");
    assert_eq!(error.details[0].code, "NOT_ON_LAST_STEP");

    let escalates = async || {
        let waiting = w.submit(w.employee, "plain", json!({})).await.unwrap();
        w.clock.advance(TimeDelta::days(2));
        assert_eq!(
            w.timeout(waiting.id, waiting.activation).await,
            TimeoutOutcome::Escalated
        );
        let after = approvals::requests::get(&w.engine(), &w.caller(w.hr), waiting.id)
            .await
            .unwrap()
            .request;
        assert_eq!(after.status, RequestStatus::InApproval);
        assert_eq!(after.current_step, Some(1));
        assert_eq!(after.assignee_membership_id, Some(w.manager2.membership_id));
    };
    set_membership_status(w.db.app_user(), &w.other, "suspended").await;
    escalates().await;
    w.store_steps(kind, json!([silent(), approve()])).await;
    escalates().await;
    assert!(w.outbox("request.approved").await.is_empty());
    assert_eq!(w.audit_rows("approvals.request.timeout_held").await, 2);
}

/// T-0236: a chosen person who has left is named in the record of the request and marked on the path; the
/// step goes on without him. A chosen person who is a party is named too. Neither gets to see the request.
#[tokio::test]
async fn a_chosen_person_who_cannot_take_the_step_is_named() {
    let w = World::new().await;
    let to_other = |spec: StepSpec| StepSpec {
        on_timeout: OnTimeout::Reassign,
        reassign_to_membership_id: Some(w.other.membership_id),
        ..spec
    };
    let kind = w
        .request_type(
            "handover",
            vec![(
                0,
                None,
                vec![to_other(manager_step(1, 2, OnTimeout::Reassign))],
            )],
        )
        .await;
    let named = person_step(w.other.membership_id, 0, OnTimeout::Escalate);
    w.request_type(
        "person",
        vec![(0, None, vec![named.clone(), role_step("hr_admin")])],
    )
    .await;
    let skipping = StepSpec {
        if_no_actor: Some(IfNoActor::Skip),
        ..named
    };
    w.request_type(
        "person_skip",
        vec![(0, None, vec![skipping, role_step("hr_admin")])],
    )
    .await;
    let mut owner_step = to_other(role_step("owner"));
    owner_step.sla_days = 2;
    w.request_type("owner_holds", vec![(0, None, vec![owner_step])])
        .await;
    let people = || async {
        approvals::config::list_chains(&w.engine(), &w.caller(w.hr), kind)
            .await
            .unwrap()
            .items[0]
            .people
            .iter()
            .map(|person| (person.membership_id, person.active))
            .collect::<Vec<_>>()
    };
    assert_eq!(people().await, [(w.other.membership_id, true)]);

    // (event, reason, the person it names) of the last row of the history.
    let last = |id: Uuid| {
        let w = &w;
        async move {
            let last = w.history(id).await.pop().unwrap();
            assert_eq!(last.actor_membership_id, None);
            assert_eq!(last.acted_as, approvals::requests::ActedAs::System);
            (last.event, last.reason, last.on_behalf_of_membership_id)
        }
    };
    let him = Some(w.other.membership_id);
    let line = |event, reason: &str| (event, Some(reason.to_owned()), him);

    // His own request: he is a party, so he never gets it.
    let own = w.submit(w.other, "handover", json!({})).await.unwrap();
    let before = w.submit(w.employee, "handover", json!({})).await.unwrap();
    let top = w
        .submit(w.employee, "owner_holds", json!({}))
        .await
        .unwrap();
    w.clock.advance(TimeDelta::days(2));
    assert_eq!(
        w.timeout(own.id, own.activation).await,
        TimeoutOutcome::Escalated
    );
    assert_eq!(
        last(own.id).await,
        line(HistoryEvent::Escalate, "self_actor")
    );

    // Chosen as the approver of his own request (q1157-2).
    let mine = w.submit(w.other, "person", json!({})).await.unwrap();
    assert_eq!(mine.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_eq!(
        last(mine.id).await,
        line(HistoryEvent::Escalate, "self_actor")
    );

    // He leaves while a request waits.
    set_membership_status(w.db.app_user(), &w.other, "suspended").await;
    assert_eq!(people().await, [(w.other.membership_id, false)]);
    assert_eq!(
        w.timeout(before.id, before.activation).await,
        TimeoutOutcome::Escalated
    );
    let gone = line(HistoryEvent::Escalate, "chosen_person_left");
    assert_eq!(last(before.id).await, gone);
    // Nobody is above the owner: the step stays his, and the record still says why nobody else has it.
    assert_eq!(
        w.timeout(top.id, top.activation).await,
        TimeoutOutcome::Unchanged
    );
    assert_eq!(last(top.id).await, gone);
    // The same job once more (q1157-5) writes nothing again.
    let lines = w.history(top.id).await.len();
    w.timeout(top.id, top.activation).await;
    assert_eq!(w.history(top.id).await.len(), lines);

    // Named as the approver of a step: handed on or skipped, by name.
    let held = w.submit(w.employee, "person", json!({})).await.unwrap();
    assert_eq!(held.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_eq!(last(held.id).await, gone);
    let skipped = w
        .submit(w.employee, "person_skip", json!({}))
        .await
        .unwrap();
    assert_eq!(skipped.current_step, Some(2));
    assert_eq!(
        last(skipped.id).await,
        line(HistoryEvent::Skip, "chosen_person_left")
    );

    // Back again, he sees none of the requests the record names him in.
    set_membership_status(w.db.app_user(), &w.other, "active").await;
    for id in [before.id, held.id, skipped.id] {
        let error = approvals::requests::get(&w.engine(), &w.caller(w.other), id)
            .await
            .unwrap_err();
        assert!(matches!(
            error.code,
            ErrorCode::NotFound | ErrorCode::Forbidden
        ));
    }
}

#[tokio::test]
async fn a_timeout_hands_the_step_to_its_named_employee() {
    let w = World::new().await;
    let reassign = |to: Uuid| StepSpec {
        reassign_to_membership_id: Some(to),
        ..manager_step(1, 2, OnTimeout::Reassign)
    };
    let handover = w
        .request_type(
            "handover",
            vec![(0, None, vec![reassign(w.other.membership_id)])],
        )
        .await;
    // After 2 days the named employee holds the step; he may decide it.
    let request = w.submit(w.employee, "handover", json!({})).await.unwrap();
    assert_eq!(
        w.timeout(request.id, request.activation).await,
        TimeoutOutcome::Ignored
    );
    w.clock.advance(TimeDelta::days(2));
    assert_eq!(
        w.timeout(request.id, request.activation).await,
        TimeoutOutcome::Reassigned
    );
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.hr), request.id)
        .await
        .unwrap();
    assert_eq!(
        detail.request.assignee_membership_id,
        Some(w.other.membership_id)
    );
    let last = detail.history.last().unwrap();
    assert_eq!(last.event, HistoryEvent::Escalate);
    assert_eq!(last.actor_membership_id, None);
    // Undecided again: he holds it already, so it goes up as ESCALATE does (HR admin).
    w.clock.advance(TimeDelta::days(2));
    assert_eq!(
        w.timeout(request.id, detail.request.activation).await,
        TimeoutOutcome::Escalated
    );
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.hr), request.id)
        .await
        .unwrap();
    assert_eq!(
        detail.request.assignee_role_code.as_deref(),
        Some("hr_admin")
    );
    let done = w
        .decide(
            w.hr,
            request.id,
            Decision::Approve,
            detail.request.activation,
        )
        .await
        .unwrap();
    assert_eq!(done.status, RequestStatus::Approved);

    // The named employee files his own request: never his own decider, it escalates instead.
    let own = w.submit(w.other, "handover", json!({})).await.unwrap();
    w.clock.advance(TimeDelta::days(2));
    assert_eq!(
        w.timeout(own.id, own.activation).await,
        TimeoutOutcome::Escalated
    );

    // Saving: the named employee must be an active member; one named next to a skip is refused.
    let save = |steps: Vec<StepSpec>| {
        let engine = w.engine();
        let hr = w.caller(w.hr);
        async move {
            approvals::config::create_chain(
                &engine,
                &hr,
                &RequestMeta::default(),
                handover,
                &ChainInput {
                    after_actions: None,
                    name: "more".into(),
                    priority: 7,
                    condition: None,
                    steps,
                    active: true,
                },
            )
            .await
            .unwrap_err()
        }
    };
    let unknown = save(vec![reassign(Uuid::now_v7())]).await;
    assert_eq!(
        unknown.details[0].field,
        "steps[0].reassign_to_membership_id"
    );
    assert_eq!(unknown.details[0].code, "NOT_FOUND");
    let both = save(vec![StepSpec {
        on_timeout: OnTimeout::AutoSkip,
        ..reassign(w.other.membership_id)
    }])
    .await;
    assert_eq!(both.details[0].field, "steps[0].reassign_to_membership_id");
    assert_eq!(both.details[0].code, "ONLY_FOR_REASSIGN");
}

#[tokio::test]
async fn a_path_can_ask_whether_the_request_was_filed_on_behalf() {
    let w = World::new().await;
    let on_behalf = json!({"field": "request.on_behalf", "op": "eq", "value": true});
    w.request_type(
        "filed",
        vec![
            (0, None, vec![manager_step(1, 0, OnTimeout::Escalate)]),
            (
                10,
                Some(on_behalf),
                vec![person_step(
                    w.manager2.membership_id,
                    0,
                    OnTimeout::Escalate,
                )],
            ),
        ],
    )
    .await;
    // For himself: the general path (his manager).
    let own = w.submit(w.employee, "filed", json!({})).await.unwrap();
    assert_eq!(own.assignee_membership_id, Some(w.manager.membership_id));
    // A fact that claims it changes nothing: the engine sets it.
    let claimed = w
        .submit(w.employee, "filed", json!({"on_behalf": true}))
        .await
        .unwrap();
    assert_eq!(
        claimed.assignee_membership_id,
        Some(w.manager.membership_id)
    );
    // HR files it for him: the on-behalf path.
    let input = SubmitInput {
        subject_ref: Some(w.employee.membership_id),
        ..new_request("filed", json!({}))
    };
    let for_him = w.submit_with(&w.engine(), w.hr, &input).await.unwrap();
    assert_eq!(
        for_him.assignee_membership_id,
        Some(w.manager2.membership_id)
    );
}

/// A kind a person must approve although it is not money. A path that lets the system or the clock approve
/// is refused when saved; one stored around the rule (or before it) waits for a person; paths of people, in
/// one step or two, work as for every type.
async fn a_person_must_approve(w: &World, module: &str, code: &str) {
    // The company's own path of two people is saved with the type.
    let two_steps = vec![
        role_step("hr_admin"),
        person_step(w.manager2.membership_id, 2, OnTimeout::Escalate),
    ];
    let review = w
        .request_type_of(Some(module), code, vec![(0, None, two_steps)])
        .await;
    let chain = |name: &str, priority, steps| ChainInput {
        after_actions: None,
        name: name.into(),
        priority,
        condition: None,
        steps,
        active: true,
    };
    let refused = [
        (vec![system_step(StepActor::AutoApprove)], "steps[0].actor"),
        (
            vec![manager_step(1, 2, OnTimeout::AutoApprove)],
            "steps[0].on_timeout",
        ),
        (
            vec![
                role_step("hr_admin"),
                manager_step(1, 2, OnTimeout::AutoSkip),
            ],
            "steps[1].on_timeout",
        ),
    ];
    for (steps, field) in refused {
        let error = approvals::config::create_chain(
            &w.engine(),
            &w.caller(w.hr),
            &RequestMeta::default(),
            review,
            &chain("automatic", 7, steps),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed, "{field}");
        assert_eq!(error.details[0].field, field);
        assert_eq!(error.details[0].code, "NOT_ALLOWED_FOR_MONEY", "{field}");
    }
    // Both people of the company's path decide; the first alone approves nothing.
    let by_people = w.submit(w.employee, code, json!({})).await.unwrap();
    assert_eq!(by_people.assignee_role_code.as_deref(), Some("hr_admin"));
    let after_first = w
        .decide(w.hr, by_people.id, Decision::Approve, by_people.activation)
        .await
        .unwrap();
    assert_eq!(after_first.status, RequestStatus::InApproval);
    assert!(w.outbox("request.approved").await.is_empty());
    let after_second = w
        .decide(
            w.manager2,
            by_people.id,
            Decision::Approve,
            after_first.activation,
        )
        .await
        .unwrap();
    assert_eq!(after_second.status, RequestStatus::Approved);
    assert_eq!(w.outbox("request.approved").await.len(), 1);

    // Stored around the rule, only an automatic step: a person holds it, nothing is approved.
    w.store_steps(
        review,
        json!([{"actor": "AUTO_APPROVE", "sla_days": 0, "on_timeout": "ESCALATE"}]),
    )
    .await;
    let held = w.submit(w.employee, code, json!({})).await.unwrap();
    assert_eq!(held.status, RequestStatus::InApproval);
    assert_eq!(held.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_eq!(
        w.history(held.id).await[1].reason.as_deref(),
        Some("auto_held")
    );
    assert_eq!(w.outbox("request.approved").await.len(), 1);

    // Stored around the rule, the clock approves or skips the last step after two days: it escalates to a
    // person, it never approves.
    for on_timeout in ["AUTO_APPROVE", "AUTO_SKIP"] {
        w.store_steps(
            review,
            json!([{"actor": "DIRECT_MANAGER", "manager_level": 1, "sla_days": 2, "on_timeout": on_timeout}]),
        )
        .await;
        let waiting = w.submit(w.employee, code, json!({})).await.unwrap();
        w.clock.advance(TimeDelta::days(2));
        assert_eq!(
            w.timeout(waiting.id, waiting.activation).await,
            TimeoutOutcome::Escalated,
            "{on_timeout}"
        );
        let after = approvals::requests::get(&w.engine(), &w.caller(w.employee), waiting.id)
            .await
            .unwrap()
            .request;
        assert_eq!(after.status, RequestStatus::InApproval, "{on_timeout}");
        assert_eq!(w.outbox("request.approved").await.len(), 1);
    }
}

/// s879-1: the review of the monthly attendance sheet is the pay gate.
#[tokio::test]
async fn a_kind_that_needs_a_person_is_never_approved_by_the_system_or_the_clock() {
    let w = World::new().await;
    a_person_must_approve(&w, "time", "attendance_review").await;

    // Another kind of the same module is not held to the rule: the system may approve it.
    let correction = w
        .request_type_of(Some("time"), "attendance_correction", Vec::new())
        .await;
    approvals::config::create_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        correction,
        &ChainInput {
            after_actions: None,
            name: "automatic".into(),
            priority: 0,
            condition: None,
            steps: vec![system_step(StepActor::AutoApprove)],
            active: true,
        },
    )
    .await
    .unwrap();
}

/// s876-4: a resignation is decided by a person, whatever the company's path says.
#[tokio::test]
async fn a_resignation_is_never_approved_by_the_system_or_the_clock() {
    let w = World::new().await;
    a_person_must_approve(&w, "exit", "resignation").await;
}

/// s938-2: the system does not reject a resignation either. The step is refused when a path is saved; one
/// stored before waits for a person. A money kind keeps its automatic rejection.
#[tokio::test]
async fn a_resignation_is_never_rejected_by_the_system() {
    let w = World::new().await;
    let kind = w
        .request_type_of(
            Some("exit"),
            "resignation",
            vec![(0, None, vec![role_step("hr_admin")])],
        )
        .await;
    let rejecting = |priority| ChainInput {
        after_actions: None,
        name: "automatic".into(),
        priority,
        condition: None,
        steps: vec![system_step(StepActor::AutoReject)],
        active: true,
    };
    let error = approvals::config::create_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        kind,
        &rejecting(7),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details[0].field, "steps[0].actor");
    w.store_steps(
        kind,
        json!([{"actor": "AUTO_REJECT", "sla_days": 0, "on_timeout": "ESCALATE"}]),
    )
    .await;
    let held = w
        .submit(w.employee, "resignation", json!({}))
        .await
        .unwrap();
    assert_eq!(held.status, RequestStatus::InApproval);
    assert_eq!(held.assignee_role_code.as_deref(), Some("hr_admin"));
    let loan = w.request_type_of(Some("loans"), "loan", Vec::new()).await;
    approvals::config::create_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        loan,
        &rejecting(0),
    )
    .await
    .unwrap();
}

/// s938-1: a held kind cannot be switched on: not when its type is created (switched on by default), and not
/// by an update. Switched off, both work.
#[tokio::test]
async fn a_kind_that_is_not_ready_cannot_be_switched_on() {
    let w = World::new().await;
    for code in approvals::kinds::NOT_READY_KINDS {
        let module = approvals::kinds::kind(code).unwrap().module;
        let input = |enabled| RequestTypeInput {
            code: Some((*code).into()),
            name_ar: "طلب تجريبي".into(),
            name_en: "Synthetic request".into(),
            module: Some(module.into()),
            enabled,
            ..RequestTypeInput::default()
        };
        let (engine, hr) = (w.engine(), w.caller(w.hr));
        let meta = RequestMeta::default();
        for enabled in [None, Some(true)] {
            let error = approvals::config::create_type(&engine, &hr, &meta, &input(enabled))
                .await
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::Conflict, "{code}");
            assert_eq!(error.details[0].field, "enabled");
            assert_eq!(error.details[0].code, "KIND_NOT_READY");
        }
        let made = approvals::config::create_type(&engine, &hr, &meta, &input(Some(false)))
            .await
            .unwrap();
        let change = |enabled| approvals::config::RequestTypeUpdate {
            name_ar: "اسم آخر".into(),
            name_en: "Another name".into(),
            enabled,
            submit_mode: SubmitMode::OwnSelf,
            category: None,
            description_ar: None,
            description_en: None,
            submit_limit: None,
            requester_can_cancel: None,
            reference_prefix: None,
        };
        let error = approvals::config::update_type(&engine, &hr, &meta, made.id, &change(true))
            .await
            .unwrap_err();
        assert_eq!(error.details[0].code, "KIND_NOT_READY");
        let renamed = approvals::config::update_type(&engine, &hr, &meta, made.id, &change(false))
            .await
            .unwrap();
        assert!(!renamed.enabled);
        assert_eq!(renamed.name_en, "Another name");
    }
}

/// s876-3: a company's own type cannot take the code of a built-in kind, with no module or another one:
/// nothing is written. The owning module's code with its module, and any other code, are free.
#[tokio::test]
async fn a_company_type_cannot_take_a_builtin_code() {
    let w = World::new().await;
    for code in approvals::kinds::codes() {
        for module in [None, Some("company_x")] {
            let error = approvals::config::create_type(
                &w.engine(),
                &w.caller(w.hr),
                &RequestMeta::default(),
                &RequestTypeInput {
                    code: Some((*code).into()),
                    name_ar: "طلب تجريبي".into(),
                    name_en: "Synthetic request".into(),
                    module: module.map(Into::into),
                    ..RequestTypeInput::default()
                },
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, ErrorCode::ValidationFailed, "{code}");
            assert_eq!(error.details.len(), 1, "{code}");
            assert_eq!(error.details[0].field, "code", "{code}");
            assert_eq!(error.details[0].code, "NOT_ALLOWED", "{code}");
        }
    }
    let types = approvals::config::list_types(&w.engine(), &w.caller(w.hr))
        .await
        .unwrap();
    assert!(types.items.is_empty());
    w.request_type_of(None, "resignation.other", Vec::new())
        .await;
    w.request_type_of(Some("exit"), "resignation", Vec::new())
        .await;
}

/// Refuses every cancel of the type `kept`, as a module's rule would.
struct RefuseCancel;

impl approvals::CancelGuard for RefuseCancel {
    fn check(&self, attempt: &approvals::CancelAttempt<'_>) -> Result<(), AppError> {
        if attempt.request_type_code == "kept" {
            return Err(AppError::new(ErrorCode::Forbidden, "Not this one."));
        }
        Ok(())
    }
}

/// What the read of a request tells its reader he may do.
#[derive(Debug, Default, PartialEq, Eq)]
struct Offered {
    decide: bool,
    send_back: bool,
    cancel: bool,
    resubmit: bool,
}

const NOTHING: Offered = Offered {
    decide: false,
    send_back: false,
    cancel: false,
    resubmit: false,
};

impl World {
    /// The engine of [`Self::engine`] with [`RefuseCancel`].
    fn guarded(&self) -> Approvals {
        self.engine().with_cancel_guard(Arc::new(RefuseCancel))
    }

    async fn offered(&self, reader: Principal, id: Uuid) -> Offered {
        let detail = approvals::requests::get(&self.guarded(), &self.caller(reader), id)
            .await
            .unwrap();
        Offered {
            decide: detail.can_decide,
            send_back: detail.can_return,
            cancel: detail.can_cancel,
            resubmit: detail.can_resubmit,
        }
    }

    async fn cancel(&self, by: Principal, id: Uuid) -> Result<RequestStatus, AppError> {
        let input = CancelInput { comment: None };
        let meta = RequestMeta::default();
        approvals::requests::cancel(&self.guarded(), &self.caller(by), &meta, id, &input)
            .await
            .map(|request| request.status)
    }

    async fn resubmit(&self, by: Principal, id: Uuid) -> Result<RequestStatus, AppError> {
        let input = ResubmitInput {
            facts: None,
            comment: None,
            answers: None,
        };
        let meta = RequestMeta::default();
        approvals::requests::resubmit(&self.guarded(), &self.caller(by), &meta, id, &input)
            .await
            .map(|request| request.status)
    }

    /// Everything that is not offered to `by` is refused when he tries it. (What is offered and works
    /// changes the request: the tests do that one by one.)
    async fn refused_unless_offered(&self, by: Principal, id: Uuid, activation: i32) {
        let offered = self.offered(by, id).await;
        if !offered.decide {
            let tried = self.decide(by, id, Decision::Approve, activation).await;
            assert!(tried.is_err(), "decide");
        }
        if !offered.send_back {
            let tried = self.decide(by, id, Decision::Return, activation).await;
            assert!(tried.is_err(), "return");
        }
        if !offered.cancel {
            assert!(self.cancel(by, id).await.is_err(), "cancel");
        }
        if !offered.resubmit {
            assert!(self.resubmit(by, id).await.is_err(), "resubmit");
        }
    }

    async fn update_type(&self, id: Uuid, code: &str, enabled: bool, requester_can_cancel: bool) {
        let input = serde_json::from_value(json!({
            "name_ar": format!("نوع {code}"), "name_en": format!("Type {code}"), "enabled": enabled,
            "submit_mode": "BOTH", "requester_can_cancel": requester_can_cancel,
        }))
        .unwrap();
        let meta = RequestMeta::default();
        approvals::config::update_type(&self.engine(), &self.caller(self.hr), &meta, id, &input)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn the_actions_a_reader_is_offered_are_those_the_server_takes() {
    let w = World::new().await;
    let one_step = || vec![(0, None, vec![manager_step(1, 0, OnTimeout::Escalate)])];
    let leave = w.request_type("leave", one_step()).await;
    let request = w.submit(w.employee, "leave", json!({})).await.unwrap();
    let (id, first) = (request.id, request.activation);

    // Waiting: the approver decides or sends it back, the requester cancels, HR cancels anyone's.
    let decider = Offered {
        decide: true,
        send_back: true,
        ..NOTHING
    };
    let canceller = Offered {
        cancel: true,
        ..NOTHING
    };
    assert_eq!(w.offered(w.manager, id).await, decider);
    assert_eq!(w.offered(w.employee, id).await, canceller);
    assert_eq!(w.offered(w.hr, id).await, canceller);
    for who in [w.manager, w.employee, w.hr] {
        w.refused_unless_offered(who, id, first).await;
    }

    // Sent back: the requester changes it or cancels it; the approver is done.
    let returned = w
        .decide(w.manager, id, Decision::Return, first)
        .await
        .unwrap();
    let requester = Offered {
        cancel: true,
        resubmit: true,
        ..NOTHING
    };
    assert_eq!(w.offered(w.employee, id).await, requester);
    assert_eq!(w.offered(w.manager, id).await, NOTHING);
    assert_eq!(w.offered(w.hr, id).await, canceller);
    for who in [w.manager, w.employee, w.hr] {
        w.refused_unless_offered(who, id, returned.activation).await;
    }
    // A type that was switched off takes nothing again.
    w.update_type(leave, "leave", false, true).await;
    assert_eq!(w.offered(w.employee, id).await, canceller);
    w.refused_unless_offered(w.employee, id, returned.activation)
        .await;
    // A type whose requester may not cancel: only HR does.
    w.update_type(leave, "leave", true, false).await;
    let only_change = Offered {
        resubmit: true,
        ..NOTHING
    };
    assert_eq!(w.offered(w.employee, id).await, only_change);
    assert_eq!(w.offered(w.hr, id).await, canceller);
    w.refused_unless_offered(w.employee, id, returned.activation)
        .await;

    // What is offered works; at the end nothing is.
    let again = w.resubmit(w.employee, id).await.unwrap();
    assert_eq!(again, RequestStatus::InApproval);
    assert_eq!(w.cancel(w.hr, id).await.unwrap(), RequestStatus::Cancelled);
    for who in [w.manager, w.employee, w.hr] {
        assert_eq!(w.offered(who, id).await, NOTHING);
        w.refused_unless_offered(who, id, returned.activation).await;
    }

    // A rule of the owning module is asked too.
    w.request_type("kept", one_step()).await;
    let kept = w.submit(w.employee, "kept", json!({})).await.unwrap();
    for who in [w.employee, w.hr] {
        assert_eq!(w.offered(who, kept.id).await, NOTHING);
        w.refused_unless_offered(who, kept.id, kept.activation)
            .await;
    }

    // A returned payroll run is sent again as a new request, never this one.
    w.request_type_of(Some("payroll"), "payroll_run", one_step())
        .await;
    let run = w
        .submit(w.employee, "payroll_run", json!({}))
        .await
        .unwrap();
    let run = w
        .decide(w.manager, run.id, Decision::Return, run.activation)
        .await
        .unwrap();
    assert_eq!(w.offered(w.employee, run.id).await, canceller);
    w.refused_unless_offered(w.employee, run.id, run.activation)
        .await;
}

impl World {
    /// `chosen` = (request, the activation the decider saw), with [`RefuseApproval`] as a module's rule.
    async fn decide_many(
        &self,
        by: Principal,
        decision: BulkDecision,
        chosen: &[(Uuid, i32)],
    ) -> Result<BulkDecisionResult, AppError> {
        let input = BulkDecisionInput {
            decision,
            requests: chosen
                .iter()
                .map(|(request_id, activation)| BulkDecisionRequest {
                    request_id: *request_id,
                    activation: *activation,
                })
                .collect(),
            comment: Some("synthetic comment".into()),
        };
        let engine = self.engine().with_decide_guard(Arc::new(RefuseApproval));
        let meta = RequestMeta::default();
        approvals::bulk::decide(&engine, &self.caller(by), &meta, &input).await
    }

    async fn status(&self, id: Uuid) -> RequestStatus {
        approvals::requests::get(&self.engine(), &self.caller(self.hr), id)
            .await
            .unwrap()
            .request
            .status
    }
}

/// The code of each row, in order; `None` = decided.
fn bulk_codes(result: &BulkDecisionResult) -> Vec<Option<&str>> {
    for item in &result.items {
        let decided = item.outcome == BulkOutcome::Decided;
        assert_eq!(item.status.is_some(), decided);
        assert_eq!(item.code.is_none(), decided);
        assert_eq!(item.message.is_none(), decided);
    }
    result
        .items
        .iter()
        .map(|item| item.code.as_deref())
        .collect()
}

/// T-0298: one refusal holds up no other request, every row says why, and what carries money is decided by nobody in a list.
#[tokio::test]
async fn several_requests_are_decided_each_for_itself_and_money_never() {
    let w = World::new().await;
    let one_step = || vec![(0, None, vec![manager_step(1, 2, OnTimeout::Escalate)])];
    let two_steps = vec![
        manager_step(1, 2, OnTimeout::Escalate),
        manager_step(2, 2, OnTimeout::Escalate),
    ];
    w.request_type("long", vec![(0, None, two_steps)]).await;
    w.request_type("short", one_step()).await;
    w.request_type("guarded", one_step()).await;
    w.request_type_of(Some("loans"), "loan", one_step()).await;
    w.request_type_of(Some("time"), "attendance_review", one_step())
        .await;
    let mut sent = Vec::new();
    for code in [
        "long",
        "short",
        "loan",
        "attendance_review",
        "guarded",
        "short",
    ] {
        let request = w.submit(w.employee, code, json!({})).await.unwrap();
        sent.push((request.id, request.activation));
    }
    let own = w.submit(w.manager, "short", json!({})).await.unwrap();

    // The list says beforehand which ones are decided on their own page.
    let page = PageRequest::new(None, None).unwrap();
    let inbox = approvals::requests::inbox(&w.engine(), &w.caller(w.manager), &page)
        .await
        .unwrap();
    let listed: Vec<_> = inbox
        .items
        .iter()
        .map(|item| (item.id, item.bulk_refusal))
        .collect();
    let (money, alone) = (BulkRefusal::CarriesMoney, BulkRefusal::DecidedAlone);
    let refusals = [None, None, Some(money), Some(alone), None, None];
    let expected: Vec<_> = sent.iter().map(|one| one.0).zip(refusals).collect();
    assert_eq!(listed, expected);

    // The last one changed since he read it; then his own, and one nobody knows.
    let mut chosen = sent.clone();
    chosen[5].1 += 1;
    chosen.extend([(own.id, own.activation), (Uuid::now_v7(), 1)]);
    let approved = w
        .decide_many(w.manager, BulkDecision::Approve, &chosen)
        .await
        .unwrap();
    let not_yours = Some("NOT_WAITING_FOR_YOU");
    assert_eq!(
        bulk_codes(&approved),
        [
            None,
            None,
            Some("CARRIES_MONEY"),
            Some("DECIDED_ALONE"),
            Some("REFUSED"),
            Some("CHANGED"),
            not_yours,
            not_yours,
        ]
    );
    assert_eq!(approved.decided, 2);
    let order: Vec<Uuid> = approved.items.iter().map(|item| item.request_id).collect();
    assert_eq!(order, chosen.iter().map(|one| one.0).collect::<Vec<_>>());
    // A further step waits on the first one.
    assert_eq!(approved.items[0].status, Some(RequestStatus::InApproval));
    assert_eq!(approved.items[1].status, Some(RequestStatus::Approved));
    for (id, _) in &chosen[2..7] {
        assert_eq!(w.status(*id).await, RequestStatus::InApproval);
    }
    let history = w.history(sent[1].0).await;
    let last = history.last().unwrap();
    assert_eq!(last.event, HistoryEvent::Approve);
    assert_eq!(last.comment.as_deref(), Some("synthetic comment"));
    assert_eq!(w.audit_rows("approvals.request.decide").await, 2);

    // Sent once more, and rejecting: what was decided is not decided again, and money stays.
    let rejected = w
        .decide_many(w.manager, BulkDecision::Reject, &sent)
        .await
        .unwrap();
    assert_eq!(
        bulk_codes(&rejected),
        [
            not_yours,
            not_yours,
            Some("CARRIES_MONEY"),
            Some("DECIDED_ALONE"),
            None,
            None,
        ]
    );
    assert_eq!(w.status(sent[4].0).await, RequestStatus::Rejected);
    assert_eq!(w.status(sent[2].0).await, RequestStatus::InApproval);

    // Whoever may not decide a request does not learn that it carries money, nor that it exists.
    let stranger = w
        .decide_many(w.other, BulkDecision::Approve, &chosen[2..4])
        .await
        .unwrap();
    assert_eq!(bulk_codes(&stranger), [not_yours, not_yours]);

    // A call that is wrong as a whole decides nothing.
    let twice = [sent[2], sent[2]];
    for (chosen, code) in [(&twice[..0], "REQUIRED"), (&twice[..], "DUPLICATE")] {
        let error = w
            .decide_many(w.manager, BulkDecision::Approve, chosen)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details[0].code, code);
    }
}

/// T-0298: the server filters one's own requests, so a closed one is found behind any number of open ones.
#[tokio::test]
async fn my_requests_are_filtered_and_counted_by_state() {
    let w = World::new().await;
    w.request_type(
        "leave",
        vec![(0, None, vec![manager_step(1, 2, OnTimeout::Escalate)])],
    )
    .await;
    let mut sent = Vec::new();
    for decision in [
        Some(Decision::Approve),
        Some(Decision::Reject),
        Some(Decision::Return),
        None,
        None,
    ] {
        let request = w.submit(w.employee, "leave", json!({})).await.unwrap();
        if let Some(decision) = decision {
            w.decide(w.manager, request.id, decision, request.activation)
                .await
                .unwrap();
        }
        sent.push(request.id);
    }
    let (engine, me) = (w.engine(), w.caller(w.employee));
    let ids = async |status, state, limit| {
        let page = PageRequest::new(Some(limit), None).unwrap();
        let filter = MyRequestsFilter {
            q: None,
            status,
            state,
        };
        let found = approvals::requests::list_mine_of(&engine, &me, &filter, &page)
            .await
            .unwrap();
        found.items.iter().map(|item| item.id).collect::<Vec<_>>()
    };
    let (open, closed) = (Some(RequestState::Open), Some(RequestState::Closed));
    // Newest first. The page of one is not empty although the newest three are open.
    assert_eq!(ids(None, closed, 1).await, [sent[1]]);
    assert_eq!(ids(None, closed, 50).await, [sent[1], sent[0]]);
    assert_eq!(ids(None, open, 50).await, [sent[4], sent[3], sent[2]]);
    let returned = Some(RequestStatus::Returned);
    assert_eq!(ids(returned, None, 50).await, [sent[2]]);
    assert_eq!(ids(returned, open, 50).await, [sent[2]]);
    assert!(ids(returned, closed, 50).await.is_empty());
    assert_eq!(ids(None, None, 50).await.len(), 5);

    let counts = approvals::requests::count_mine(&engine, &me, None)
        .await
        .unwrap();
    let expected = approvals::counts::RequestStatusCounts {
        all: 5,
        in_approval: 2,
        approved: 1,
        rejected: 1,
        returned: 1,
        cancelled: 0,
    };
    assert_eq!(counts, expected);
    // Each reads only his own.
    let other = approvals::requests::count_mine(&engine, &w.caller(w.manager), None)
        .await
        .unwrap();
    assert_eq!(other, approvals::counts::RequestStatusCounts::default());
}

/// T-0298: a request is found by its type and by its number, and the counts follow the search.
#[tokio::test]
async fn my_requests_are_searched_by_type_and_number() {
    let w = World::new().await;
    w.request_type(
        "leave",
        vec![(0, None, vec![manager_step(1, 2, OnTimeout::Escalate)])],
    )
    .await;
    let first = w.submit(w.employee, "leave", json!({})).await.unwrap().id;
    let second = w.submit(w.employee, "leave", json!({})).await.unwrap().id;
    let (engine, me) = (w.engine(), w.caller(w.employee));
    let page = PageRequest::new(None, None).unwrap();
    let text = first.to_string();
    let number = text[text.len() - 8..].to_uppercase();
    for (q, expected) in [
        ("synthetic REQ", vec![second, first]),
        (" تجريبي ", vec![second, first]),
        ("  ", vec![second, first]),
        (number.as_str(), vec![first]),
        // Too short for a number: read as words only.
        (&number[..3], vec![]),
        // Nothing typed is a pattern.
        ("%", vec![]),
    ] {
        let filter = MyRequestsFilter {
            q: Some(q.into()),
            ..MyRequestsFilter::default()
        };
        let found = approvals::requests::list_mine_of(&engine, &me, &filter, &page)
            .await
            .unwrap();
        let ids: Vec<_> = found.items.iter().map(|item| item.id).collect();
        assert_eq!(ids, expected, "{q}");
        let counts = approvals::requests::count_mine(&engine, &me, Some(q))
            .await
            .unwrap();
        assert_eq!(counts.all, i64::try_from(expected.len()).unwrap(), "{q}");
    }
    let long = "a".repeat(101);
    let refused = approvals::requests::count_mine(&engine, &me, Some(&long))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ValidationFailed);
    assert_eq!(refused.details[0].code, "TOO_LONG");
}

/// T-0298: an approver finds what waits for him and what was decided by him or in his name, and nobody else's.
#[tokio::test]
async fn my_approvals_hold_what_waits_and_what_i_decided() {
    use approvals::my_approvals::{MyApprovalsFilter, counts, list};

    let w = World::new().await;
    let two = vec![
        manager_step(1, 2, OnTimeout::Escalate),
        manager_step(2, 2, OnTimeout::Escalate),
    ];
    w.request_type("leave", vec![(0, None, two)]).await;
    let mut sent = Vec::new();
    for decision in [
        Some(Decision::Approve),
        Some(Decision::Reject),
        Some(Decision::Return),
        None,
    ] {
        let request = w.submit(w.employee, "leave", json!({})).await.unwrap();
        if let Some(decision) = decision {
            w.decide(w.manager, request.id, decision, request.activation)
                .await
                .unwrap();
        }
        sent.push(request.id);
    }
    // His own never waits for him and is no approval of his.
    w.submit(w.manager, "leave", json!({})).await.unwrap();

    let engine = w.engine();
    let ids = async |who, filter: MyApprovalsFilter, limit| {
        let page = PageRequest::new(Some(limit), None).unwrap();
        let found = list(&engine, &w.caller(who), &filter, &page).await.unwrap();
        found
            .items
            .iter()
            .map(|item| (item.request.id, item.waiting))
            .collect::<Vec<_>>()
    };
    let all = || MyApprovalsFilter::default();
    let waiting = |waiting| MyApprovalsFilter {
        waiting: Some(waiting),
        ..all()
    };
    let status = |status| MyApprovalsFilter {
        status: Some(status),
        ..all()
    };
    let (approved, rejected, returned, open) = (sent[0], sent[1], sent[2], sent[3]);
    let rest = [(returned, false), (rejected, false), (approved, false)];
    assert_eq!(
        ids(w.manager, all(), 50).await,
        [&[(open, true)], &rest[..]].concat()
    );
    assert_eq!(ids(w.manager, all(), 1).await, [(open, true)]);
    assert_eq!(ids(w.manager, waiting(true), 50).await, [(open, true)]);
    assert_eq!(ids(w.manager, waiting(false), 50).await, rest);
    assert_eq!(
        ids(w.manager, status(RequestStatus::InApproval), 50).await,
        [(open, true), (approved, false)]
    );
    assert_eq!(
        ids(w.manager, status(RequestStatus::Rejected), 50).await,
        [(rejected, false)]
    );
    let counted = counts(&engine, &w.caller(w.manager), None).await.unwrap();
    assert_eq!(counted.waiting, 1);
    let states = approvals::counts::RequestStatusCounts {
        all: 4,
        in_approval: 2,
        approved: 0,
        rejected: 1,
        returned: 1,
        cancelled: 0,
    };
    assert_eq!(counted.states, states);
    let nothing = counts(&engine, &w.caller(w.manager), Some("nothing like it"))
        .await
        .unwrap();
    assert_eq!((nothing.waiting, nothing.states.all), (0, 0));

    // The second step waits for the next manager; the requester and a stranger have none.
    assert!(
        ids(w.manager2, waiting(true), 50)
            .await
            .contains(&(approved, true))
    );
    for nobody in [w.employee, w.other] {
        assert!(ids(nobody, all(), 50).await.is_empty());
        let counted = counts(&engine, &w.caller(nobody), None).await.unwrap();
        assert_eq!((counted.waiting, counted.states.all), (0, 0));
    }

    // What a delegate decides is an approval of both.
    approvals::delegations::create(
        &engine,
        &w.caller(w.manager),
        &RequestMeta::default(),
        &DelegationInput {
            from_membership_id: None,
            to_membership_id: w.other.membership_id,
            request_type_id: None,
            starts_on: CivilDate::from_ymd(2026, 12, 13).unwrap(),
            ends_on: CivilDate::from_ymd(2026, 12, 20).unwrap(),
        },
    )
    .await
    .unwrap();
    assert_eq!(ids(w.other, all(), 50).await, [(open, true)]);
    let now = approvals::requests::get(&engine, &w.caller(w.other), open)
        .await
        .unwrap();
    w.decide(w.other, open, Decision::Reject, now.request.activation)
        .await
        .unwrap();
    assert_eq!(ids(w.other, all(), 50).await, [(open, false)]);
    assert_eq!(ids(w.manager, all(), 1).await, [(open, false)]);
}

/// T-0236: a path is copied switched off and removed for good; a request that waits on it goes on, and the last path without
/// conditions stays.
#[tokio::test]
async fn a_path_is_copied_and_removed() {
    use approvals::config::{ChainCopyInput, copy_chain, list_chains, remove_chain};

    let w = World::new().await;
    let condition = json!({"field": "request.days", "op": "gte", "value": 5});
    let step = || vec![manager_step(1, 2, OnTimeout::Escalate)];
    let request_type = w
        .request_type(
            "leave",
            vec![(5, Some(condition.clone()), step()), (0, None, step())],
        )
        .await;
    let (engine, hr) = (w.engine(), w.caller(w.hr));
    let meta = RequestMeta::default();
    let listed = async || list_chains(&engine, &hr, request_type).await.unwrap().items;
    let chains = listed().await;
    let (long, fallback) = (chains[0].clone(), chains[1].clone());
    let waiting = w
        .submit(w.employee, "leave", json!({"days": 6}))
        .await
        .unwrap();
    assert_eq!(waiting.chain_id, long.id);

    let named = |name: &str| ChainCopyInput { name: name.into() };
    let copy = copy_chain(&engine, &hr, &meta, long.id, &named(" Second "))
        .await
        .unwrap();
    assert_eq!(
        (copy.name.as_str(), copy.active, copy.version),
        ("Second", false, 1)
    );
    assert_eq!(copy.condition, Some(condition));
    assert_eq!((&copy.steps, copy.priority), (&long.steps, long.priority));
    assert_eq!(listed().await.len(), 3);
    let nameless = copy_chain(&engine, &hr, &meta, long.id, &named(" "))
        .await
        .unwrap_err();
    assert_eq!(nameless.details[0].field, "name");

    // Only who manages the types.
    for who in [w.manager, w.employee] {
        let who = w.caller(who);
        let copied = copy_chain(&engine, &who, &meta, long.id, &named("No")).await;
        assert_eq!(copied.unwrap_err().code, ErrorCode::Forbidden);
        let removed = remove_chain(&engine, &who, &meta, long.id, None).await;
        assert_eq!(removed.unwrap_err().code, ErrorCode::Forbidden);
    }

    let conflict = |result: Result<(), AppError>| {
        let error = result.unwrap_err();
        assert_eq!(error.code, ErrorCode::Conflict);
        error.details[0].code.clone()
    };
    let stale = remove_chain(&engine, &hr, &meta, long.id, Some(long.version + 1)).await;
    assert_eq!(conflict(stale), "STALE_VERSION");
    let last = remove_chain(&engine, &hr, &meta, fallback.id, None).await;
    assert_eq!(conflict(last), "LAST_FALLBACK");
    remove_chain(&engine, &hr, &meta, long.id, Some(long.version))
        .await
        .unwrap();
    let left: Vec<_> = listed().await.iter().map(|chain| chain.id).collect();
    assert_eq!(left, [fallback.id, copy.id]);
    // Gone for every use.
    let again = remove_chain(&engine, &hr, &meta, long.id, None).await;
    assert_eq!(again.unwrap_err().code, ErrorCode::NotFound);
    let copied = copy_chain(&engine, &hr, &meta, long.id, &named("No")).await;
    assert_eq!(copied.unwrap_err().code, ErrorCode::NotFound);

    // The waiting request goes on; a new one takes the path that is left.
    let approved = w
        .decide(w.manager, waiting.id, Decision::Approve, waiting.activation)
        .await
        .unwrap();
    assert_eq!(approved.status, RequestStatus::Approved);
    let next = w
        .submit(w.employee, "leave", json!({"days": 6}))
        .await
        .unwrap();
    assert_eq!(next.chain_id, fallback.id);

    // Another path without conditions: now this one may go.
    let second = copy_chain(&engine, &hr, &meta, fallback.id, &named("Other"))
        .await
        .unwrap();
    let input = ChainInput {
        after_actions: None,
        name: second.name.clone(),
        priority: 1,
        condition: None,
        steps: second.steps.clone(),
        active: true,
    };
    approvals::config::update_chain(&engine, &hr, &meta, second.id, None, &input)
        .await
        .unwrap();
    remove_chain(&engine, &hr, &meta, fallback.id, None)
        .await
        .unwrap();
}

/// T-0236: who the path names is told once the request is approved, in the app or also by mail, with the text of the company
/// as it was at the approval; nobody is told the same thing twice, and a repeated job adds nothing.
#[tokio::test]
async fn a_path_tells_people_after_the_approval() {
    use approvals::after_actions::{AfterAction, AfterActionKind, AfterActionTo, PathTexts, run};
    use approvals::config::{ChainCopyInput, copy_chain, list_chains, update_chain};

    let w = World::new().await;
    let steps = || vec![manager_step(1, 2, OnTimeout::Escalate)];
    let request_type = w.request_type("leave", vec![(0, None, steps())]).await;
    let (engine, hr) = (w.engine(), w.caller(w.hr));
    let meta = RequestMeta::default();
    let chain = list_chains(&engine, &hr, request_type).await.unwrap().items[0].clone();
    assert!(chain.after_actions.is_empty());

    let action = |kind, to, text_en: Option<&str>| AfterAction {
        kind,
        to,
        text_ar: None,
        text_en: text_en.map(str::to_owned),
    };
    let person = |who: Principal| AfterActionTo {
        membership_ids: vec![who.membership_id],
        ..AfterActionTo::default()
    };
    let save = async |actions: Option<Vec<AfterAction>>| {
        let input = ChainInput {
            name: chain.name.clone(),
            priority: 0,
            condition: None,
            steps: steps(),
            active: true,
            after_actions: actions,
        };
        update_chain(&engine, &hr, &meta, chain.id, None, &input).await
    };
    let to_role = |code: &str| AfterActionTo {
        role_codes: vec![code.to_owned()],
        ..AfterActionTo::default()
    };
    let requester = AfterActionTo {
        requester: true,
        ..AfterActionTo::default()
    };
    let stranger = AfterActionTo {
        membership_ids: vec![Uuid::now_v7()],
        ..AfterActionTo::default()
    };
    let refused = save(Some(vec![action(
        AfterActionKind::Notice,
        AfterActionTo::default(),
        None,
    )]))
    .await
    .unwrap_err();
    assert_eq!(refused.details[0].field, "after_actions[0].to");
    let refused = save(Some(vec![
        action(AfterActionKind::Notice, to_role("no_such_role"), None),
        action(AfterActionKind::Email, stranger, None),
    ]))
    .await
    .unwrap_err();
    let fields: Vec<_> = refused.details.iter().map(|d| d.field.as_str()).collect();
    assert_eq!(
        fields,
        [
            "after_actions[0].to.role_codes[0]",
            "after_actions[1].to.membership_ids[0]"
        ]
    );

    let actions = vec![
        action(
            AfterActionKind::Notice,
            to_role("hr_admin"),
            Some(" Bring the papers "),
        ),
        action(
            AfterActionKind::Email,
            person(w.other),
            Some("Bring the papers"),
        ),
        // The one who sent it knows already: no second notice, but a mail about the first.
        action(AfterActionKind::Email, requester, None),
        action(AfterActionKind::Notice, person(w.employee), None),
    ];
    let saved = save(Some(actions)).await.unwrap();
    assert_eq!(saved.after_actions.len(), 4);
    assert_eq!(
        saved.after_actions[0].text_en.as_deref(),
        Some("Bring the papers")
    );
    let named: Vec<_> = saved.people.iter().map(|one| one.membership_id).collect();
    assert!(named.contains(&w.other.membership_id) && named.contains(&w.employee.membership_id));
    // A page that knows nothing of them leaves them as they are; a copy takes them along.
    assert_eq!(save(None).await.unwrap().after_actions, saved.after_actions);
    let copy_name = ChainCopyInput {
        name: "Copy".into(),
    };
    let copy = copy_chain(&engine, &hr, &meta, chain.id, &copy_name).await;
    assert_eq!(copy.unwrap().after_actions, saved.after_actions);

    let request = w
        .submit(w.employee, "leave", json!({"days": 2}))
        .await
        .unwrap();
    let run_job = async || {
        let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
        let written = run(&engine, &mut tx, request.id).await.unwrap();
        tx.commit().await.unwrap();
        written
    };
    // Nothing before the approval.
    assert_eq!(run_job().await, 0);
    w.decide(w.manager, request.id, Decision::Approve, request.activation)
        .await
        .unwrap();
    // The path changes before the job runs: the request goes by what was there at its approval.
    save(Some(Vec::new())).await.unwrap();
    assert_eq!(run_job().await, 2);
    assert_eq!(run_job().await, 0);

    // (kind, in the app only, mail asked) of each person's notices about the approval.
    let has = async |who: Principal| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let rows: Vec<(bool, bool)> = sqlx::query_as(
            "SELECT in_app_only, mail_asked FROM notifications WHERE tenant_id = $1 \
               AND recipient_membership_id = $2 AND kind = 'REQUEST_APPROVED'",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(who.membership_id)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows
    };
    assert_eq!(has(w.hr).await, [(true, false)]);
    assert_eq!(has(w.other).await, [(false, true)]);
    assert_eq!(has(w.employee).await, [(false, true)]);
    assert!(has(w.manager).await.is_empty());

    // The reader sees the text; the row holds only the number of the action.
    let module = alerts::Alerts::new(
        w.db.app_user().clone(),
        w.clock.clone(),
        Arc::new(alerts::NoNames),
    )
    .with_texts(Arc::new(PathTexts));
    let page = PageRequest::new(None, None).unwrap();
    let text_for = async |who: Principal| {
        let filter = alerts::inbox::NotificationFilter::default();
        let list = alerts::inbox::list(&module, &w.caller(who), filter, &page)
            .await
            .unwrap();
        list.items
            .into_iter()
            .find(|one| one.entity_id == request.id && one.params.message_no.is_some())
            .and_then(|one| one.message?.text_en)
    };
    assert_eq!(text_for(w.hr).await.as_deref(), Some("Bring the papers"));
    assert_eq!(text_for(w.other).await.as_deref(), Some("Bring the papers"));
    assert_eq!(text_for(w.employee).await, None);
}

/// The whole way of an action: the approval publishes its event, the relay writes the job, the worker's handler runs it, and the notices
/// are there. The handler once expected another payload than the relay writes, and every such job died.
#[tokio::test]
async fn the_actions_of_a_path_go_through_the_queue() {
    use approvals::after_actions::{
        AFTER_ACTIONS, AfterAction, AfterActionKind, AfterActionTo, AfterActionsHandler,
    };
    use approvals::config::{list_chains, update_chain};
    use jobs::{JobOptions, Registry as JobRegistry, Retry, Worker, WorkerConfig};

    let w = World::new().await;
    let steps = || vec![manager_step(1, 2, OnTimeout::Escalate)];
    let request_type = w.request_type("leave", vec![(0, None, steps())]).await;
    let (engine, hr) = (w.engine(), w.caller(w.hr));
    let chain = list_chains(&engine, &hr, request_type).await.unwrap().items[0].clone();
    let tell = |kind, who: Principal| AfterAction {
        kind,
        to: AfterActionTo {
            membership_ids: vec![who.membership_id],
            ..AfterActionTo::default()
        },
        text_ar: None,
        text_en: Some("Bring the papers".to_owned()),
    };
    let input = ChainInput {
        name: chain.name.clone(),
        priority: 0,
        condition: None,
        steps: steps(),
        active: true,
        after_actions: Some(vec![
            tell(AfterActionKind::Notice, w.other),
            tell(AfterActionKind::Email, w.hr),
        ]),
    };
    update_chain(
        &engine,
        &hr,
        &RequestMeta::default(),
        chain.id,
        None,
        &input,
    )
    .await
    .unwrap();
    let request = w
        .submit(w.employee, "leave", json!({"days": 2}))
        .await
        .unwrap();
    w.decide(w.manager, request.id, Decision::Approve, request.activation)
        .await
        .unwrap();

    // As `bins/worker` wires it.
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            AFTER_ACTIONS,
            AfterActionsHandler::new(w.engine()),
            JobOptions::default(),
        )
        .unwrap();
    registry
        .subscribe(approvals::REQUEST_APPROVED, AFTER_ACTIONS, Retry::UpTo(3))
        .unwrap();
    let config = WorkerConfig::new("after-actions-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    let mut left = 20;
    while worker.run_once().await.unwrap() > 0 {
        left -= 1;
        assert!(left > 0, "the queue did not drain");
    }

    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let ended: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT outcome, last_error FROM jobs WHERE tenant_id = $1 AND kind = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(AFTER_ACTIONS.as_str())
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(ended, [("done".to_owned(), None)]);
    // (who, mail asked) of every notice with a text of the path.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut told: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT recipient_membership_id, mail_asked FROM notifications WHERE tenant_id = $1 AND entity_id = $2 \
           AND kind = 'REQUEST_APPROVED' AND recipient_membership_id <> $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(request.id)
    .bind(w.employee.membership_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    told.sort_unstable();
    let mut expected = vec![(w.other.membership_id, false), (w.hr.membership_id, true)];
    expected.sort_unstable();
    assert_eq!(told, expected);
}
