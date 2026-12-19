//! Spec approvals-engine §12 against a real database (synthetic data only): chain selection,
//! decisions, self-approval, HR_ADMIN fallback, return + resubmit, delegation window, timeouts with a
//! fake clock, history per request and per actor, the outbox event, and the schema guards.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess, Subject};
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::condition::Facts;
use approvals::config::{ChainInput, RequestTypeInput, SubmitMode};
use approvals::delegations::DelegationInput;
use approvals::org::{OrgDirectory, OrgFuture};
use approvals::requests::{
    CancelInput, Decision, DecisionInput, HistoryEvent, RequestStatus, ResubmitInput, SubmitInput,
};
use approvals::timeout::TimeoutOutcome;
use approvals::{Approvals, MembershipDirectory};
use audit::RequestMeta;
use chrono::{TimeDelta, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use serde_json::json;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, approvals::PERMISSIONS]);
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

    fn department_head<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _subject_ref: Uuid,
        _excluded: &'a [Uuid],
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(async { Ok(None) })
    }

    fn facts<'a>(&'a self, _tx: &'a mut TenantTx, _subject_ref: Uuid) -> OrgFuture<'a, Facts> {
        Box::pin(async { Ok(json!({"grade": "g7"}).as_object().cloned().unwrap()) })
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
            employee,
            other,
        }
    }

    fn engine(&self) -> Approvals {
        let mut org = FakeOrg::default();
        org.managers.insert(
            self.employee.membership_id,
            vec![self.manager.membership_id, self.manager2.membership_id],
        );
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
        let created = approvals::config::create_type(
            &engine,
            &hr,
            &RequestMeta::default(),
            &RequestTypeInput {
                code: Some(code.into()),
                name_ar: "طلب تجريبي".into(),
                name_en: "Synthetic request".into(),
                module: module.map(Into::into),
                enabled: Some(true),
                submit_mode: Some(SubmitMode::Both),
                ..RequestTypeInput::default()
            },
        )
        .await
        .unwrap();
        for (priority, condition, steps) in chains {
            approvals::config::create_chain(
                &engine,
                &hr,
                &RequestMeta::default(),
                created.id,
                &ChainInput {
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
    let big = json!({"field": "request.amount_halalas", "op": "gte", "value": 1_000_000});
    let grade = json!({"field": "employee.grade", "op": "eq", "value": "g9"});
    w.request_type(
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
            (20, Some(grade), vec![role_step("owner")]),
        ],
    )
    .await;
    // Big amount → priority 10 (the priority-20 chain needs grade g9; the employee is g7).
    let big = w
        .submit(w.employee, "loan", json!({"amount_halalas": 5_000_000}))
        .await
        .unwrap();
    assert_eq!(big.assignee_membership_id, Some(w.manager.membership_id));
    // Small amount → the fallback (no condition).
    let small = w
        .submit(w.employee, "loan", json!({"amount_halalas": 1}))
        .await
        .unwrap();
    assert_eq!(small.assignee_role_code.as_deref(), Some("hr_admin"));
    assert_ne!(small.chain_id, big.chain_id);

    // No fallback and no match → 422, nothing written.
    w.request_type(
        "letter",
        vec![(
            5,
            Some(json!({"field": "request.kind", "op": "eq", "value": "x"})),
            vec![role_step("hr_admin")],
        )],
    )
    .await;
    let error = w
        .submit(w.employee, "letter", json!({"kind": "y"}))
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
    for code in approvals::money::MONEY_TYPES
        .iter()
        .chain(approvals::money::OTHER_BUILTIN_TYPES)
    {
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

/// T-0186: for EVERY built-in type the facts stay those of the record, and the path is chosen from
/// them, whatever the resubmit carries; the request goes on as usual. A payroll run is not
/// resubmitted at all (T-0185).
#[tokio::test]
async fn a_resubmitted_builtin_request_keeps_the_facts_of_its_record() {
    let w = World::new().await;
    for code in approvals::money::MONEY_TYPES
        .iter()
        .chain(approvals::money::OTHER_BUILTIN_TYPES)
    {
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
            if *code == "payroll_run" {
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
        if *code != "payroll_run" {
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
