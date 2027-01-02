//! T-0250 S3 / T-0280 against a real PostgreSQL (migration 0127): a pay group approved by its own people, and its payroll
//! managers. Two groups with different approvers; the order; the switch while a run is open, sent, returned and reopened;
//! an approver who left or who sent the run; what each role opens inside its group and nowhere else; who may give a role;
//! two people saving at once; another company. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput, HistoryEvent, RequestDetail};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use loans::loans::PayoutMethod;
use payroll::Payroll;
use payroll::calculation_settings::CalculationSettingsInput;
use payroll::group_rights::{GroupRight, GroupRole};
use payroll::pay_group_people::{
    PayGroupApprovalInput, PayGroupManagerInput, PayGroupManagersInput, PayGroupPeople, get, mine,
    set_approval, set_managers,
};
use payroll::pay_groups::{PayGroupInput, PayGroupMemberInput, PayGroupRunInput};
use payroll::payments::{SalaryPaymentAction, SalaryPaymentInput, SalaryPaymentTarget};
use payroll::reopen::PayrollRunReopenInput;
use payroll::run_operations::{self, OperationStatus, RunAction, RunActionHandler};
use payroll::runs::{EntryKind, PayrollRun, RunEntryInput, RunFilter, RunStatus};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    alerts::PERMISSIONS,
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    owner: Principal,
    hr: Principal,
    entity: Uuid,
    /// E1, E2, E3: all in the default group at first.
    people: Vec<Uuid>,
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

/// 11 April 2027: January to March 2027 are over, and nobody has a punch.
fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2027, 4, 11, 9, 0, 0).unwrap(),
    ))
}

async fn world() -> World {
    let db = TestDb::create().await;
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
    let module = Payroll::new(
        db.app_user().clone(),
        clock(),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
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

async fn group(w: &World, name: &str) -> Uuid {
    payroll::pay_groups::create(
        &w.module,
        &caller(&w.owner),
        &meta(),
        &PayGroupInput {
            legal_entity_id: w.entity,
            name_ar: name.into(),
            name_en: None,
        },
    )
    .await
    .unwrap()
    .id
}

/// A member with the role of any employee, so without a payroll right of the company.
async fn staff(w: &World) -> Principal {
    member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await
}

/// E1 is paid by a new group from January 2027 on, E2 by another one.
async fn two_groups(w: &World) -> (Uuid, Uuid) {
    let (a, b) = (group(w, "أ").await, group(w, "ب").await);
    for (group, employee) in [(a, w.people[0]), (b, w.people[1])] {
        let input = PayGroupMemberInput {
            employee_id: employee,
            from_month: "2027-01".into(),
            expected_pay_group_id: None,
        };
        payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), group, &input)
            .await
            .unwrap();
    }
    (a, b)
}

async fn approval_by(
    w: &World,
    who: &Principal,
    group: Uuid,
    on: bool,
    people: &[&Principal],
    version: i32,
) -> Result<PayGroupPeople, AppError> {
    let input = PayGroupApprovalInput {
        approval_required: on,
        approver_membership_ids: people.iter().map(|p| p.membership_id).collect(),
        expected_version: version,
    };
    set_approval(&w.module, &caller(who), &meta(), group, &input).await
}

/// Saved by the HR admin on the version that stands.
async fn approval(w: &World, group: Uuid, on: bool, people: &[&Principal]) -> PayGroupPeople {
    let version = read(w, &w.hr, group).await.unwrap().version;
    approval_by(w, &w.hr, group, on, people, version)
        .await
        .unwrap()
}

async fn read(w: &World, who: &Principal, group: Uuid) -> Result<PayGroupPeople, AppError> {
    get(&w.module, &caller(who), group).await
}

async fn managers_by(
    w: &World,
    who: &Principal,
    group: Uuid,
    managers: &[(&Principal, GroupRole)],
    version: i32,
) -> Result<PayGroupPeople, AppError> {
    let input = PayGroupManagersInput {
        managers: managers
            .iter()
            .map(|(member, role)| PayGroupManagerInput {
                membership_id: member.membership_id,
                role: *role,
            })
            .collect(),
        expected_version: version,
    };
    set_managers(&w.module, &caller(who), &meta(), group, &input).await
}

async fn managers(w: &World, group: Uuid, list: &[(&Principal, GroupRole)]) -> PayGroupPeople {
    let version = read(w, &w.owner, group).await.unwrap().version;
    managers_by(w, &w.owner, group, list, version)
        .await
        .unwrap()
}

async fn open_by(
    w: &World,
    who: &Principal,
    group: Uuid,
    month: &str,
) -> Result<PayrollRun, AppError> {
    let input = PayGroupRunInput {
        month: month.into(),
        is_trial: false,
    };
    payroll::pay_groups::create_run(&w.module, &caller(who), &meta(), group, &input).await
}

async fn calculate_by(w: &World, who: &Principal, run: Uuid) -> Result<PayrollRun, AppError> {
    payroll::runs::calculate_run(&w.module, &caller(who), &meta(), run).await
}

async fn send_by(w: &World, who: &Principal, run: Uuid) -> Result<PayrollRun, AppError> {
    payroll::runs::review(&w.module, &caller(who), &meta(), run).await
}

/// A calculated run of the group for January 2027.
async fn calculated(w: &World, group: Uuid) -> Uuid {
    let run = open_by(w, &w.hr, group, "2027-01").await.unwrap().id;
    calculate_by(w, &w.hr, run).await.unwrap();
    run
}

/// Sent by the HR admin: the approval request.
async fn sent(w: &World, run: Uuid) -> Uuid {
    let run = send_by(w, &w.hr, run).await.unwrap();
    assert_eq!(run.status, RunStatus::Reviewed);
    run.approval_request_id.unwrap()
}

async fn request(w: &World, id: Uuid) -> RequestDetail {
    approvals::requests::get(&w.module.attendance.approvals, &caller(&w.owner), id)
        .await
        .unwrap()
}

async fn decide(w: &World, who: &Principal, id: Uuid, decision: Decision) -> Result<(), AppError> {
    let input = DecisionInput {
        decision,
        activation: request(w, id).await.request.activation,
        comment: Some("Synthetic comment".into()),
    };
    approvals::requests::decide(
        &w.module.attendance.approvals,
        &caller(who),
        &meta(),
        id,
        &input,
    )
    .await
    .map(|_| ())
}

/// The people the request names, in order, and none for a step by role.
fn named(detail: &RequestDetail) -> Vec<Option<Uuid>> {
    detail.steps.iter().map(|step| step.membership_id).collect()
}

fn ids(people: &[&Principal]) -> Vec<Option<Uuid>> {
    people.iter().map(|p| Some(p.membership_id)).collect()
}

async fn drain(w: &World) {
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
    let handler = RunActionHandler {
        module: Payroll::new(
            w.db.app_worker().clone(),
            clock(),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        access: Arc::new(RoleAccess),
    };
    for action in RunAction::ALL {
        registry
            .register_job(action.kind(), handler.clone(), jobs::JobOptions::default())
            .unwrap();
    }
    let config = WorkerConfig::new("pay-group-people-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

async fn status(w: &World, run: Uuid) -> RunStatus {
    payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
        .status
}

#[track_caller]
fn refused<T: std::fmt::Debug>(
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
fn forbidden<T: std::fmt::Debug>(answer: Result<T, AppError>, what: &str) {
    assert_eq!(answer.unwrap_err().code, ErrorCode::Forbidden, "{what}");
}

#[tokio::test]
async fn each_group_is_approved_by_its_own_people_in_their_order() {
    let w = world().await;
    let (a, b) = two_groups(&w).await;
    let (first, second, other) = (staff(&w).await, staff(&w).await, staff(&w).await);
    let page = approval(&w, a, true, &[&first, &second]).await;
    assert!(page.approval_required && page.may_change_approval);
    let shown: Vec<_> = page
        .approvers
        .iter()
        .map(|p| (p.position, p.membership_id, p.active))
        .collect();
    assert_eq!(
        shown,
        [
            (1, first.membership_id, true),
            (2, second.membership_id, true)
        ]
    );
    approval(&w, b, true, &[&other]).await;

    let (run_a, run_b) = (calculated(&w, a).await, calculated(&w, b).await);
    let (of_a, of_b) = (sent(&w, run_a).await, sent(&w, run_b).await);
    assert_eq!(named(&request(&w, of_a).await), ids(&[&first, &second]));
    assert_eq!(named(&request(&w, of_b).await), ids(&[&other]));

    // The second one waits for the first; the approver of the other group and the sender decide nothing here.
    for who in [&second, &other, &w.hr] {
        assert!(decide(&w, who, of_a, Decision::Approve).await.is_err());
    }
    decide(&w, &first, of_a, Decision::Approve).await.unwrap();
    drain(&w).await;
    assert_eq!(status(&w, run_a).await, RunStatus::Reviewed);
    decide(&w, &second, of_a, Decision::Approve).await.unwrap();
    drain(&w).await;
    assert_eq!(status(&w, run_a).await, RunStatus::Approved);
    assert_eq!(status(&w, run_b).await, RunStatus::Reviewed);
    // Every step is in the history, in its order.
    let steps: Vec<_> = request(&w, of_a)
        .await
        .history
        .into_iter()
        .filter(|entry| entry.event == HistoryEvent::Approve)
        .map(|entry| (entry.step, entry.actor_membership_id))
        .collect();
    assert_eq!(
        steps,
        [
            (Some(1), Some(first.membership_id)),
            (Some(2), Some(second.membership_id))
        ]
    );

    // The default group was never touched: the company's path (the owner), and no path of the type changed or was added.
    let rest = open_default(&w).await;
    let detail = request(&w, sent(&w, rest).await).await;
    assert_eq!(detail.steps[0].role_code.as_deref(), Some("owner"));
    let engine = &w.module.attendance.approvals;
    let kind = detail.request.request_type_id;
    let paths = approvals::config::list_chains(engine, &caller(&w.owner), kind)
        .await
        .unwrap();
    assert_eq!(paths.items.len(), 1);
    w.db.drop_database().await;
}

async fn open_default(w: &World) -> Uuid {
    let input = payroll::runs::PayrollRunInput {
        legal_entity_id: w.entity,
        month: "2027-01".into(),
    };
    let run = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
    calculate_by(w, &w.hr, run.id).await.unwrap();
    run.id
}

#[tokio::test]
async fn a_change_reaches_the_next_sending_and_never_a_run_already_sent() {
    let w = world().await;
    let (a, _) = two_groups(&w).await;
    let (first, second) = (staff(&w).await, staff(&w).await);
    let run = calculated(&w, a).await;

    // Switched on while the run is open: it is sent to the approver.
    approval(&w, a, true, &[&first]).await;
    let request_1 = sent(&w, run).await;
    // Changed and switched off while it is sent: it keeps the approver it was sent with.
    approval(&w, a, true, &[&second]).await;
    approval(&w, a, false, &[&second]).await;
    assert_eq!(named(&request(&w, request_1).await), ids(&[&first]));
    assert!(
        decide(&w, &second, request_1, Decision::Return)
            .await
            .is_err()
    );
    decide(&w, &first, request_1, Decision::Return)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(status(&w, run).await, RunStatus::Calculated);

    // Returned, and off now: the company's path, never no approval. The list is kept.
    calculate_by(&w, &w.hr, run).await.unwrap();
    let request_2 = sent(&w, run).await;
    let detail = request(&w, request_2).await;
    assert_eq!(detail.steps[0].role_code.as_deref(), Some("owner"));
    let page = read(&w, &w.hr, a).await.unwrap();
    assert!(!page.approval_required);
    assert_eq!(page.approvers[0].membership_id, second.membership_id);
    // On again while that one is sent: the owner still decides it.
    approval(&w, a, true, &[&second]).await;
    assert!(
        decide(&w, &second, request_2, Decision::Approve)
            .await
            .is_err()
    );
    decide(&w, &w.owner, request_2, Decision::Approve)
        .await
        .unwrap();
    drain(&w).await;
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();

    // Reopened: the new sending goes to the group's approver of today.
    let input = PayrollRunReopenInput {
        reason: "Synthetic reason for reopening".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
    calculate_by(&w, &w.hr, run).await.unwrap();
    let request_3 = sent(&w, run).await;
    assert_eq!(named(&request(&w, request_3).await), ids(&[&second]));
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_approver_who_left_or_who_sent_the_run_hands_his_step_on() {
    let w = world().await;
    let (a, b) = two_groups(&w).await;
    let (gone, stays) = (staff(&w).await, staff(&w).await);
    let version = approval(&w, a, true, &[&gone, &stays]).await.version;
    // The HR admin approves group B and also sends its run.
    approval(&w, b, true, &[&w.hr]).await;
    set_membership_status(w.db.app_user(), &gone, "suspended").await;
    let page = read(&w, &w.hr, a).await.unwrap();
    let active: Vec<bool> = page.approvers.iter().map(|p| p.active).collect();
    assert_eq!(active, [false, true]);

    let (run_a, run_b) = (calculated(&w, a).await, calculated(&w, b).await);
    for (run, reason) in [(run_a, "chosen_person_left"), (run_b, "self_actor")] {
        let detail = request(&w, sent(&w, run).await).await;
        // The sender is the only HR admin, so the step goes to the owner, with a line that says why.
        assert_eq!(
            detail.request.assignee_role_code.as_deref(),
            Some("owner"),
            "{reason}"
        );
        assert!(
            detail
                .history
                .iter()
                .any(|h| h.reason.as_deref() == Some(reason)),
            "{reason}"
        );
        assert!(
            decide(&w, &w.hr, detail.request.id, Decision::Approve)
                .await
                .is_err()
        );
    }

    // A list with him in it is not saved again; switching off is possible, and on again only without him.
    let field = "approver_membership_ids[0]";
    let again = approval_by(&w, &w.hr, a, true, &[&gone], version).await;
    refused(again, ErrorCode::ValidationFailed, field, "NOT_FOUND");
    let off = approval_by(&w, &w.hr, a, false, &[&gone, &stays], version)
        .await
        .unwrap();
    let on = approval_by(&w, &w.hr, a, true, &[&gone, &stays], off.version).await;
    refused(on, ErrorCode::ValidationFailed, field, "NOT_FOUND");
    let on = approval_by(&w, &w.hr, a, true, &[&stays], off.version)
        .await
        .unwrap();
    assert_eq!(on.approvers.len(), 1);
    w.db.drop_database().await;
}

/// q984-1, -2, -6: a new hire who only fills his file is neither manager nor approver and is not offered; who may not open
/// requests is no approver; the managers stay in the order they were saved in.
#[tokio::test]
async fn who_can_be_chosen_and_in_which_order_the_managers_stand() {
    let w = world().await;
    let (a, _) = two_groups(&w).await;
    let no_role = access::testing::member(w.db.migrator(), w.db.app_user(), w.tenant, &[]).await;
    // A person of another company who was invited here to fill his file, as the accept door writes him.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let mut hire = access::testing::member(w.db.migrator(), w.db.app_user(), other, &[]).await;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    hire.membership_id = sqlx::query_scalar(
        "INSERT INTO user_memberships (tenant_id, user_id, status, kind) VALUES ($1, $2, 'active', 'prehire') \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(hire.user_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let bad = ErrorCode::ValidationFailed;
    let (first, second) = (staff(&w).await, staff(&w).await);
    let field = "approver_membership_ids[1]";
    let answer = approval_by(&w, &w.hr, a, true, &[&first, &hire], 1).await;
    refused(answer, bad, field, "NOT_FOUND");
    let answer = approval_by(&w, &w.hr, a, true, &[&first, &no_role], 1).await;
    refused(answer, bad, field, "CANNOT_DECIDE");
    let viewer = GroupRole::RunViewer;
    let answer = managers_by(&w, &w.owner, a, &[(&hire, viewer)], 1).await;
    refused(answer, bad, "managers[0]", "NOT_FOUND");

    // The database refuses the pre-hire row too.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query(
        "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, created_by_membership_id) \
         VALUES ($1, $2, $3, 'RUN_VIEWER', $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(a)
    .bind(hire.membership_id)
    .bind(w.owner.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert!(error.to_string().contains("pre-hire"), "{error}");
    drop(tx);

    let page = kernel::PageRequest::new(None, None).unwrap();
    let offered =
        payroll::pay_group_people::candidates(&w.module, &caller(&w.owner), a, None, &page)
            .await
            .unwrap()
            .items;
    let able = |who: &Principal| {
        offered
            .iter()
            .find(|one| one.membership_id == who.membership_id)
            .map(|one| one.can_decide)
    };
    assert_eq!(
        (able(&hire), able(&no_role), able(&first)),
        (None, Some(false), Some(true))
    );
    let saved = approval_by(&w, &w.hr, a, true, &[&first], 1).await.unwrap();
    assert!(saved.approvers[0].can_decide);

    // The saved order, whatever the roles are; a new order alone is a change.
    let admin = GroupRole::PayrollAdmin;
    let lists = [
        vec![(&second, viewer), (&first, admin)],
        vec![(&first, admin), (&second, viewer)],
        vec![(&no_role, viewer), (&first, admin), (&second, viewer)],
    ];
    let mut version = saved.version;
    for list in lists {
        let saved = managers_by(&w, &w.owner, a, &list, version).await.unwrap();
        let order: Vec<Uuid> = saved.managers.iter().map(|m| m.membership_id).collect();
        let wanted: Vec<Uuid> = list.iter().map(|(who, _)| who.membership_id).collect();
        assert_eq!((order, saved.version), (wanted, version + 1));
        version = saved.version;
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_is_refused_when_the_approvers_are_saved() {
    let w = world().await;
    let (a, _) = two_groups(&w).await;
    let (one, two) = (staff(&w).await, staff(&w).await);
    let untouched = read(&w, &w.hr, a).await.unwrap();
    assert_eq!((untouched.version, untouched.approval_required), (1, false));
    assert!(untouched.approvers.is_empty() && untouched.managers.is_empty());
    let list = "approver_membership_ids";
    let bad = ErrorCode::ValidationFailed;
    refused(
        approval_by(&w, &w.hr, a, true, &[], 1).await,
        bad,
        list,
        "REQUIRED",
    );
    let twice = approval_by(&w, &w.hr, a, true, &[&one, &one], 1).await;
    refused(twice, bad, "approver_membership_ids[1]", "DUPLICATE");
    let many = [&one; 21];
    refused(
        approval_by(&w, &w.hr, a, true, &many, 1).await,
        bad,
        list,
        "TOO_MANY",
    );
    // Who prepares payroll but may change no approval path changes this one neither.
    let officer = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrOfficer,
    )
    .await;
    forbidden(
        approval_by(&w, &officer, a, true, &[&one], 1).await,
        "officer",
    );
    assert!(!read(&w, &officer, a).await.unwrap().may_change_approval);
    let unknown = approval_by(&w, &w.hr, Uuid::now_v7(), true, &[&one], 1).await;
    assert_eq!(unknown.unwrap_err().code, ErrorCode::NotFound);

    // Off with nobody, on, emptied, on again: one chain, and the order is the saved one.
    let on = approval_by(&w, &w.hr, a, true, &[&one, &two], 1)
        .await
        .unwrap();
    let same = approval_by(&w, &w.hr, a, true, &[&one, &two], on.version)
        .await
        .unwrap();
    assert_eq!(same.version, on.version);
    let empty = approval_by(&w, &w.hr, a, false, &[], on.version)
        .await
        .unwrap();
    assert!(empty.approvers.is_empty());
    let on = approval_by(&w, &w.hr, a, true, &[&two, &one], empty.version)
        .await
        .unwrap();
    let order: Vec<Uuid> = on.approvers.iter().map(|p| p.membership_id).collect();
    assert_eq!(order, [two.membership_id, one.membership_id]);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'payroll.pay_group.update_approval'",
    )
    .bind(a)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let chains: i64 =
        sqlx::query_scalar("SELECT count(*) FROM approval_chains WHERE bound_to = $1")
            .bind(a)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((audited, chains), (3, 1));
    w.db.drop_database().await;
}

#[tokio::test]
async fn of_two_people_saving_at_once_the_second_reads_again() {
    let w = world().await;
    let (a, _) = two_groups(&w).await;
    let (one, two) = (staff(&w).await, staff(&w).await);
    let (by_one, by_two): ([&Principal; 1], [&Principal; 1]) = ([&one], [&two]);
    let (x, y) = tokio::join!(
        approval_by(&w, &w.hr, a, true, &by_one, 1),
        approval_by(&w, &w.owner, a, true, &by_two, 1),
    );
    let (saved, late) = if x.is_ok() { (x, y) } else { (y, x) };
    refused(
        late,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    let saved = saved.unwrap();
    assert_eq!(read(&w, &w.hr, a).await.unwrap().approvers, saved.approvers);
    // The managers stand on the same version.
    let old = managers_by(&w, &w.owner, a, &[(&one, GroupRole::RunViewer)], 1).await;
    refused(
        old,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    w.db.drop_database().await;
}

fn bonus(employee: Uuid) -> RunEntryInput {
    RunEntryInput {
        employee_id: employee,
        kind: EntryKind::Addition,
        code: Some("BONUS".into()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(10_000)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    }
}

#[tokio::test]
async fn a_run_executor_works_on_his_group_and_on_no_other() {
    let w = world().await;
    let (a, b) = two_groups(&w).await;
    let (executor, approver) = (staff(&w).await, staff(&w).await);
    let me = caller(&executor);
    let m = &w.module;
    forbidden(
        open_by(&w, &executor, a, "2027-01").await,
        "before the role",
    );
    assert!(mine(m, &me).await.unwrap().items.is_empty());
    managers(&w, a, &[(&executor, GroupRole::RunExecutor)]).await;
    approval(&w, a, true, &[&approver]).await;
    let other = calculated(&w, b).await;

    // His whole month: open, calculate, an addition, calculate, send, and lock once approved.
    let run = open_by(&w, &executor, a, "2027-01").await.unwrap().id;
    calculate_by(&w, &executor, run).await.unwrap();
    payroll::runs::add_entry(m, &me, &meta(), run, &bonus(w.people[0]))
        .await
        .unwrap();
    calculate_by(&w, &executor, run).await.unwrap();
    let request_id = send_by(&w, &executor, run)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();
    // He sent it, so he never approves it; the group's approver does.
    assert!(
        decide(&w, &executor, request_id, Decision::Approve)
            .await
            .is_err()
    );
    decide(&w, &approver, request_id, Decision::Approve)
        .await
        .unwrap();
    drain(&w).await;
    let locked = payroll::runs::lock(m, &me, &meta(), run).await.unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    payroll::summary_pdf::pdf(m, &me, &meta(), run, Default::default())
        .await
        .unwrap();

    // The lists show his group only.
    let page = PageRequest {
        limit: 50,
        cursor: None,
    };
    let runs = payroll::runs::list(m, &me, RunFilter::default(), &page)
        .await
        .unwrap();
    assert_eq!(runs.items.iter().map(|r| r.id).collect::<Vec<_>>(), [run]);
    let groups = payroll::pay_groups::list(m, &me, None).await.unwrap();
    assert_eq!(groups.items.iter().map(|g| g.id).collect::<Vec<_>>(), [a]);
    let month = payroll::month_overview::overview(m, &me, None, "2027-01")
        .await
        .unwrap();
    assert_eq!(
        month
            .items
            .iter()
            .map(|g| g.pay_group_id)
            .collect::<Vec<_>>(),
        [a]
    );
    let own = mine(m, &me).await.unwrap().items;
    assert_eq!(
        (own.len(), own[0].pay_group_id, own[0].role),
        (1, a, GroupRole::RunExecutor)
    );

    // Nothing of the other group, and nothing outside his rights in his own.
    forbidden(read(&w, &executor, b).await, "the page of the other group");
    forbidden(open_by(&w, &executor, b, "2027-02").await, "open");
    forbidden(calculate_by(&w, &executor, other).await, "calculate");
    forbidden(send_by(&w, &executor, other).await, "send");
    forbidden(payroll::runs::get(m, &me, other).await, "read");
    forbidden(payroll::runs::list_entries(m, &me, other).await, "entries");
    forbidden(
        payroll::payslips::list(m, &me, other, &page).await,
        "payslips",
    );
    forbidden(
        payroll::summary::summary(m, &me, other, &Default::default()).await,
        "summary",
    );
    forbidden(
        payroll::runs::add_entry(m, &me, &meta(), other, &bonus(w.people[1])).await,
        "add",
    );
    forbidden(payroll::payments::list(m, &me, other).await, "payments");
    forbidden(
        payroll::runs::get(m, &me, Uuid::now_v7()).await,
        "an unknown run",
    );
    let nothing = CalculationSettingsInput::default();
    let set = payroll::calculation_settings::set(m, &me, &meta(), Some(a), &nothing).await;
    forbidden(set, "settings of his group");
    let new = PayGroupInput {
        legal_entity_id: w.entity,
        name_ar: "ج".into(),
        name_en: None,
    };
    forbidden(
        payroll::pay_groups::create(m, &me, &meta(), &new).await,
        "a new group",
    );
    let place = PayGroupMemberInput {
        employee_id: w.people[2],
        from_month: "2027-06".into(),
        expected_pay_group_id: None,
    };
    forbidden(
        payroll::pay_groups::place(m, &me, &meta(), a, &place).await,
        "a move",
    );
    forbidden(payroll::gosi::list(m, &me).await, "company-wide data");
    let page_a = read(&w, &executor, a).await.unwrap();
    assert!(!page_a.may_change_approval && page_a.roles.iter().all(|r| !r.may_assign));
    forbidden(
        approval_by(&w, &executor, a, false, &[], page_a.version).await,
        "approvers",
    );
    let admin = [(&executor, GroupRole::PayrollAdmin)];
    forbidden(
        managers_by(&w, &executor, a, &admin, page_a.version).await,
        "his own role",
    );

    // The role is taken: nothing is left of it.
    managers(&w, a, &[]).await;
    forbidden(payroll::runs::get(m, &me, run).await, "after the role");
    assert!(mine(m, &me).await.unwrap().items.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn each_role_gives_what_its_table_says_and_no_more() {
    let w = world().await;
    let (a, _) = two_groups(&w).await;
    let m = &w.module;
    let mut members = Vec::new();
    for role in GroupRole::ALL {
        members.push((staff(&w).await, role));
    }
    let list: Vec<(&Principal, GroupRole)> = members.iter().map(|(p, r)| (p, *r)).collect();
    let page = managers(&w, a, &list).await;
    assert_eq!(page.managers.len(), GroupRole::ALL.len());
    assert!(
        page.roles
            .iter()
            .all(|role| role.may_assign && role.rights == role.role.rights())
    );
    let run = calculated(&w, a).await;
    let settings = CalculationSettingsInput::default();
    for (member, role) in &members {
        let me = caller(member);
        // Refused for the state of the run and not for the right: he may do it.
        let may = |answer: Result<(), AppError>| {
            answer
                .err()
                .is_none_or(|error| error.code != ErrorCode::Forbidden)
        };
        let pay = payment(Vec::new());
        let by_hand = payroll::outside_payments::OutsidePaymentInput {
            items: Vec::new(),
            paid_on: kernel::CivilDate::from_ymd(2027, 1, 30).unwrap(),
            reference: None,
            idempotency_key: Uuid::now_v7(),
        };
        let asked = [
            (
                GroupRight::View,
                may(payroll::runs::get(m, &me, run).await.map(|_| ())),
            ),
            (
                GroupRight::Prepare,
                may(calculate_by(&w, member, run).await.map(|_| ())),
            ),
            (
                GroupRight::EditAmounts,
                may(
                    payroll::runs::add_entry(m, &me, &meta(), run, &bonus(w.people[0]))
                        .await
                        .map(|_| ()),
                ),
            ),
            (
                GroupRight::Lock,
                may(payroll::runs::lock(m, &me, &meta(), run).await.map(|_| ())),
            ),
            (
                GroupRight::Export,
                may(
                    payroll::summary_pdf::pdf(m, &me, &meta(), run, Default::default())
                        .await
                        .map(|_| ()),
                ),
            ),
            (
                GroupRight::RecordPayments,
                may(payroll::payments::record(m, &me, &meta(), run, &pay)
                    .await
                    .map(|_| ())),
            ),
            (
                GroupRight::PayOutside,
                may(
                    payroll::outside_payments::record(m, &me, &meta(), run, &by_hand)
                        .await
                        .map(|_| ()),
                ),
            ),
            (
                GroupRight::ChangeSettings,
                may(
                    payroll::calculation_settings::set(m, &me, &meta(), Some(a), &settings)
                        .await
                        .map(|_| ()),
                ),
            ),
        ];
        for (right, allowed) in asked {
            assert_eq!(allowed, role.gives(right), "{role:?} {right:?}");
        }
        // Reopening and the settings of the company are in no role.
        let company = payroll::calculation_settings::set(m, &me, &meta(), None, &settings).await;
        forbidden(company, "company settings");
        let input = PayrollRunReopenInput {
            reason: "Synthetic reason for reopening".into(),
            expected_reopen_count: 0,
            acknowledge_bank_file: false,
        };
        forbidden(
            payroll::reopen::reopen(m, &me, &meta(), run, &input).await,
            "reopen",
        );
    }
    w.db.drop_database().await;
}

/// The page starts its work through the queue: the worker asks for the right again, as the member who asked.
#[tokio::test]
async fn the_worker_does_what_a_run_executor_asks_and_stops_when_his_role_is_taken() {
    let w = world().await;
    let (a, b) = two_groups(&w).await;
    let (executor, colleague) = (staff(&w).await, staff(&w).await);
    let both = [
        (&executor, GroupRole::RunExecutor),
        (&colleague, GroupRole::RunViewer),
    ];
    managers(&w, a, &both).await;
    let run = open_by(&w, &executor, a, "2027-01").await.unwrap().id;
    let other = calculated(&w, b).await;
    let me = caller(&executor);
    let start = async |action, run| {
        let key = Uuid::now_v7();
        run_operations::start(
            &w.module,
            &me,
            &meta(),
            action,
            run,
            key,
            payroll::runs::Accepts::default(),
        )
        .await
    };
    let read = async |who: &Principal, id| run_operations::read(&w.module, &caller(who), id).await;
    let queued = start(RunAction::Calculate, run).await.unwrap();
    drain(&w).await;
    let done = read(&executor, queued.id).await.unwrap();
    assert_eq!(done.status, OperationStatus::Succeeded);
    assert_eq!(status(&w, run).await, RunStatus::Calculated);
    // A colleague of the group reads the operation, a stranger does not learn of it.
    assert!(read(&colleague, queued.id).await.is_ok());
    let stranger = staff(&w).await;
    assert_eq!(
        read(&stranger, queued.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    for action in [RunAction::Calculate, RunAction::Review, RunAction::Lock] {
        forbidden(start(action, other).await, "the other group");
    }

    // The role is taken after he asked and before the worker begins.
    let queued = start(RunAction::Review, run).await.unwrap();
    managers(&w, a, &[]).await;
    drain(&w).await;
    let failed = read(&executor, queued.id).await.unwrap();
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(status(&w, run).await, RunStatus::Calculated);
    w.db.drop_database().await;
}

fn payment(payslips: Vec<SalaryPaymentTarget>) -> SalaryPaymentInput {
    SalaryPaymentInput {
        payslips,
        paid_on: "2027-02-01".parse().unwrap(),
        method: PayoutMethod::BankTransfer,
        reference: Some("SYN-1".into()),
        method_reason: None,
        note: None,
        idempotency_key: Uuid::now_v7(),
    }
}

#[tokio::test]
async fn a_payment_officer_records_payments_of_his_group() {
    let w = world().await;
    let (a, _) = two_groups(&w).await;
    let officer = staff(&w).await;
    managers(&w, a, &[(&officer, GroupRole::PaymentOfficer)]).await;
    let run = calculated(&w, a).await;
    decide(&w, &w.owner, sent(&w, run).await, Decision::Approve)
        .await
        .unwrap();
    drain(&w).await;
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let me = caller(&officer);
    let list = payroll::payments::list(&w.module, &me, run).await.unwrap();
    // Paying with the next salary reaches another run: a right of the company only.
    assert!(
        list.items[0]
            .allowed_actions
            .contains(&SalaryPaymentAction::Record)
    );
    assert!(
        !list.items[0]
            .allowed_actions
            .contains(&SalaryPaymentAction::Carry)
    );
    let all = payroll::payments::list(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert!(
        all.items[0]
            .allowed_actions
            .contains(&SalaryPaymentAction::Carry)
    );
    let targets = vec![SalaryPaymentTarget {
        payslip_id: list.items[0].payslip_id,
        expected_version: list.items[0].version,
    }];
    let paid = payroll::payments::record(&w.module, &me, &meta(), run, &payment(targets))
        .await
        .unwrap();
    assert!(
        !paid.items[0]
            .allowed_actions
            .contains(&SalaryPaymentAction::Record)
    );
    forbidden(calculate_by(&w, &officer, run).await, "calculate");
    w.db.drop_database().await;
}

#[tokio::test]
async fn nobody_gives_a_right_he_does_not_have() {
    let w = world().await;
    let (a, _) = two_groups(&w).await;
    let (one, two) = (staff(&w).await, staff(&w).await);
    // The HR admin holds every payroll right but may assign no role; the page says so.
    let viewer = [(&one, GroupRole::RunViewer)];
    forbidden(
        managers_by(&w, &w.hr, a, &viewer, 1).await,
        "without the right to assign",
    );
    assert!(
        read(&w, &w.hr, a)
            .await
            .unwrap()
            .roles
            .iter()
            .all(|r| !r.may_assign)
    );
    // With it, and with the payroll rights of an HR officer (reading only), he gives nothing that does more.
    let limited = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrOfficer,
    )
    .await;
    sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
         SELECT tenant_id, id, p FROM roles, unnest(ARRAY['platform.role.assign', 'payroll.run.export']) AS p \
         WHERE tenant_id = $1 AND code = 'hr_officer'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&w.db.admin_pool().await)
    .await
    .unwrap();
    let page = managers_by(&w, &limited, a, &viewer, 1).await.unwrap();
    let may: Vec<GroupRole> = page
        .roles
        .iter()
        .filter(|r| r.may_assign)
        .map(|r| r.role)
        .collect();
    assert_eq!(may, [GroupRole::RunViewer, GroupRole::PayrollAccountant]);
    for role in [
        GroupRole::PayrollAdmin,
        GroupRole::RunExecutor,
        GroupRole::PaymentOfficer,
    ] {
        let more = [(&one, GroupRole::RunViewer), (&two, role)];
        forbidden(
            managers_by(&w, &limited, a, &more, page.version).await,
            role.as_db(),
        );
    }
    // Neither does he take one away; what stays as it was is not judged.
    let both = [(&one, GroupRole::RunViewer), (&two, GroupRole::RunExecutor)];
    let version = managers(&w, a, &both).await.version;
    forbidden(
        managers_by(&w, &limited, a, &viewer, version).await,
        "take away",
    );
    let changed = [
        (&one, GroupRole::PayrollAccountant),
        (&two, GroupRole::RunExecutor),
    ];
    let page = managers_by(&w, &limited, a, &changed, version)
        .await
        .unwrap();
    let roles: Vec<GroupRole> = page.managers.iter().map(|m| m.role).collect();
    assert_eq!(
        roles,
        [GroupRole::PayrollAccountant, GroupRole::RunExecutor]
    );

    let twice = [(&one, GroupRole::RunViewer), (&one, GroupRole::RunExecutor)];
    let answer = managers_by(&w, &w.owner, a, &twice, page.version).await;
    refused(
        answer,
        ErrorCode::ValidationFailed,
        "managers[1]",
        "DUPLICATE",
    );
    // Who lost his access is shown so, his role gives nothing, and he is made a manager nowhere else.
    set_membership_status(w.db.app_user(), &two, "suspended").await;
    let page = read(&w, &w.owner, a).await.unwrap();
    assert_eq!(
        page.managers.iter().map(|m| m.active).collect::<Vec<_>>(),
        [true, false]
    );
    let b = group(&w, "د").await;
    let answer = managers_by(&w, &w.owner, b, &[(&two, GroupRole::RunViewer)], 1).await;
    refused(
        answer,
        ErrorCode::ValidationFailed,
        "managers[0]",
        "NOT_FOUND",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn another_company_reads_and_changes_nothing() {
    let w = world().await;
    let (a, _) = two_groups(&w).await;
    let executor = staff(&w).await;
    managers(&w, a, &[(&executor, GroupRole::RunExecutor)]).await;
    let run = calculated(&w, a).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let clerk = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::Employee,
    )
    .await;
    assert_eq!(
        read(&w, &stranger, a).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    let answer = approval_by(&w, &stranger, a, true, &[&stranger], 2).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    let answer = managers_by(&w, &stranger, a, &[(&clerk, GroupRole::RunViewer)], 2).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    forbidden(
        payroll::runs::get(&w.module, &caller(&clerk), run).await,
        "a run",
    );
    assert!(
        mine(&w.module, &caller(&clerk))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    // A member of another company is nobody here.
    let answer = approval_by(&w, &w.hr, a, true, &[&stranger], 2).await;
    refused(
        answer,
        ErrorCode::ValidationFailed,
        "approver_membership_ids[0]",
        "NOT_FOUND",
    );
    let answer = managers_by(&w, &w.owner, a, &[(&stranger, GroupRole::RunViewer)], 2).await;
    refused(
        answer,
        ErrorCode::ValidationFailed,
        "managers[0]",
        "NOT_FOUND",
    );
    w.db.drop_database().await;
}
