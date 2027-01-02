//! T-0118 leave against a real PostgreSQL (TestDb): the whole flow request → approvals chain
//! (direct manager through the people directory, then HR) → outbox → worker job → balance, the
//! labour-law checks, sick tiers, rejection, idempotency and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use files::{FileAction, FileOwner};
use jobs::{DomainEvent, Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, TenantContext};
use leave::Leave;
use leave::balances::LeaveBalance;
use leave::cancel::{
    CancelLeaveInput, LeaveCancellationRefusal, LeaveDays, LeavePayRun, LeavePayRunStatus, PayRuns,
    PayRunsFuture,
};
use leave::law::PayTier;
use leave::paper::{LeavePaper, LeavePapers, PAPER_OWNER_TYPE};
use leave::requests::{LeaveRequest, LeaveRequestInput, LeaveStatus};
use serde_json::json;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    alerts::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    leave: Leave,
    owner: Principal,
    hr: Principal,
    manager: Principal,
    staff: Principal,
    /// Employees: the manager (linked to `manager`), staff (linked to `staff`, 8 years of
    /// service, reports to the manager) and a FEMALE new hire without a user.
    manager_employee: Uuid,
    staff_employee: Uuid,
    newbie_employee: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn date(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(y, m, d).unwrap()
}

fn input(
    employee: Option<Uuid>,
    code: &str,
    start: CivilDate,
    end: CivilDate,
) -> LeaveRequestInput {
    LeaveRequestInput {
        day_part: None,
        outside_window_reason: None,
        employee_id: employee,
        leave_type_code: code.into(),
        start_date: start,
        end_date: end,
        note: Some("synthetic note".into()),
        paper_file_ids: Vec::new(),
        event_date: None,
    }
}

fn field_codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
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
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, gender: &'static str, hire: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', $3, $4::date, $5) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(gender)
        .bind(hire)
        .bind(entity)
    };
    let manager_employee = employee("MGR", "MALE", "2015-01-01")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let staff_employee = employee("STAFF", "MALE", "2019-01-01")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let newbie_employee = employee("NEW", "FEMALE", "2026-11-01")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    for (id, membership) in [
        (manager_employee, manager.membership_id),
        (staff_employee, staff.membership_id),
    ] {
        people::directory::seed_user_link(&mut tx, id, membership)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id IN ($3, $4)")
        .bind(t)
        .bind(manager_employee)
        .bind(staff_employee)
        .bind(newbie_employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let leave = Leave::new(db.app_user().clone(), clock);
    World {
        db,
        tenant,
        leave,
        owner,
        hr,
        manager,
        staff,
        manager_employee,
        staff_employee,
        newbie_employee,
    }
}

/// Runs the worker until the queue is empty (outbox dispatch, then the decision jobs).
async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            leave::decision::DECISION_JOB,
            leave::decision::DecisionHandler {
                payroll_locks: Arc::new(attendance::NoPayrollLocks),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry
            .subscribe(event, leave::decision::DECISION_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("leave-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

async fn annual(w: &World, employee: Uuid, who: &Principal) -> LeaveBalance {
    leave::balances::get(&w.leave, &caller(who), employee, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|b| b.leave_type_code == "annual")
        .unwrap()
}

async fn decide(w: &World, who: &Principal, request: &LeaveRequest, decision: Decision) {
    let engine = &w.leave.approvals;
    let id = request.approval_request_id.unwrap();
    let detail = approvals::requests::get(engine, &caller(&w.owner), id)
        .await
        .unwrap();
    approvals::requests::decide(
        engine,
        &caller(who),
        &RequestMeta::default(),
        id,
        &DecisionInput {
            decision,
            activation: detail.request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
}

async fn reload(w: &World, request: &LeaveRequest) -> LeaveRequest {
    leave::requests::get(&w.leave, &caller(&w.owner), request.id)
        .await
        .unwrap()
}

#[tokio::test]
async fn annual_leave_runs_through_manager_then_hr_and_deducts_the_balance() {
    let w = world().await;
    let meta = RequestMeta::default();
    // Seeded on first use: 18 statutory types (T-0178), the Saudi holidays, the approvals type `leave`.
    let types = leave::types::list(&w.leave, &caller(&w.staff))
        .await
        .unwrap();
    assert_eq!(types.items.len(), 18);
    let holidays = leave::holidays::list(&w.leave, &caller(&w.staff), 2026)
        .await
        .unwrap();
    // T-0254 S4: one range per holiday, PROPOSED until HR confirms the dates.
    assert_eq!(
        holidays.items.len(),
        4,
        "Founding Day, Eid al-Fitr (4 days), Eid al-Adha (4 days), National Day"
    );
    assert!(
        holidays
            .items
            .iter()
            .all(|h| h.status == leave::holidays::HolidayStatus::Proposed)
    );
    // A company holiday inside the leave: Sun 13 – Sat 19 Dec = 5 working days − 1 holiday.
    leave::holidays::create(
        &w.leave,
        &caller(&w.hr),
        &meta,
        &leave::holidays::HolidayInput::one_day(
            date(2026, 12, 15),
            "COMPANY_DAY",
            "يوم الشركة",
            "Company day",
        ),
    )
    .await
    .unwrap();
    let count = leave::requests::day_count(
        &w.leave,
        &caller(&w.staff),
        "annual",
        date(2026, 12, 13),
        date(2026, 12, 19),
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        (count.calendar_days, count.working_days, count.days),
        (7, 4, 4)
    );

    // Accrual: 5 years at 21/365 per day, then 30/365 (hire 2019-01-01, today 2026-12-11).
    let before = annual(&w, w.staff_employee, &w.staff).await;
    let expected = leave::law::accrued_x100(
        chrono::NaiveDate::from_ymd_opt(2019, 1, 1).unwrap(),
        chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
        21,
        30,
        5,
    );
    assert_eq!(before.entitled_x100, expected);
    assert_eq!((before.used_x100, before.pending_x100), (0, 0));
    // Carry-over cap (T-0118b, default 30 days): every service year end up to 2026-01-01 cuts
    // what is held above 30 days.
    let forfeited = leave::law::forfeited_x100(
        chrono::NaiveDate::from_ymd_opt(2019, 1, 1).unwrap(),
        chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
        leave::law::Accrual {
            per_year: 21,
            per_year_after: 30,
            threshold_years: 5,
        },
        3000,
        0,
        &[],
    );
    assert!(forfeited > 0);
    assert_eq!(before.forfeited_x100, forfeited);
    assert_eq!(before.available_x100, expected - forfeited);
    // T-0140 (UAT L12): the balance says why those days are not counted.
    let not_counted = before.not_counted.clone().unwrap();
    assert_eq!(not_counted.days_x100, forfeited);
    assert_eq!(
        not_counted.reason,
        leave::balances::LeaveNotCountedReason::CarryOverCap
    );
    assert_eq!(not_counted.carry_over_max_days, 30);

    // The staff member asks for himself.
    let request = leave::requests::submit(
        &w.leave,
        &caller(&w.staff),
        &meta,
        &input(None, "annual", date(2026, 12, 13), date(2026, 12, 19)),
    )
    .await
    .unwrap();
    assert_eq!((request.days, request.status), (4, LeaveStatus::Pending));
    assert_eq!(request.employee_id, w.staff_employee);
    assert_eq!(
        request.pay_breakdown,
        vec![PayTier {
            days: 4,
            pay_bp: 10_000
        }]
    );
    assert_eq!(
        annual(&w, w.staff_employee, &w.staff).await.pending_x100,
        400
    );

    // Step 1 is the direct manager's own user (people directory), step 2 the HR administrator.
    let approval_id = request.approval_request_id.unwrap();
    let detail = approvals::requests::get(&w.leave.approvals, &caller(&w.owner), approval_id)
        .await
        .unwrap();
    assert_eq!(detail.request.subject_ref, w.staff_employee);
    assert_eq!(
        detail.request.assignee_membership_id,
        Some(w.manager.membership_id)
    );
    decide(&w, &w.manager, &request, Decision::Approve).await;
    let detail = approvals::requests::get(&w.leave.approvals, &caller(&w.owner), approval_id)
        .await
        .unwrap();
    assert_eq!(
        detail.request.assignee_role_code.as_deref(),
        Some("hr_admin")
    );
    decide(&w, &w.hr, &request, Decision::Approve).await;

    // Pending until the post-approval action runs.
    assert_eq!(reload(&w, &request).await.status, LeaveStatus::Pending);
    drain(&w).await;
    let approved = reload(&w, &request).await;
    assert_eq!(approved.status, LeaveStatus::Approved);
    assert!(approved.decided_at.is_some());
    let after = annual(&w, w.staff_employee, &w.staff).await;
    assert_eq!((after.used_x100, after.pending_x100), (400, 0));
    assert_eq!(after.available_x100, before.available_x100 - 400);

    // The same event again: nothing is deducted twice.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    jobs::publish(
        &mut tx,
        DomainEvent::new(
            approvals::REQUEST_APPROVED,
            json!({"request_id": approval_id, "request_type_code": "leave", "module": "leave",
                   "entity_ref": request.id, "round": 1}),
        ),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    drain(&w).await;
    assert_eq!(annual(&w, w.staff_employee, &w.staff).await.used_x100, 400);

    // The employee sees only his own data; the manager sees his report's.
    let own = leave::requests::list(
        &w.leave,
        &caller(&w.staff),
        &Default::default(),
        &kernel::PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(own.items.len(), 1);
    assert!(
        leave::balances::get(&w.leave, &caller(&w.manager), w.staff_employee, None)
            .await
            .is_ok()
    );
    let refused = leave::balances::get(&w.leave, &caller(&w.staff), w.manager_employee, None)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// T-0140 (UAT L5): the approval views carry the names of the requester, the subject, the
/// assignee and the history actors — to those who may see the request; anyone else still gets
/// nothing (403 on the detail, an empty inbox).
#[tokio::test]
async fn approval_views_name_the_people_only_for_those_who_may_see_the_request() {
    let w = world().await;
    let meta = RequestMeta::default();
    let request = leave::requests::submit(
        &w.leave,
        &caller(&w.staff),
        &meta,
        &input(None, "annual", date(2026, 12, 13), date(2026, 12, 14)),
    )
    .await
    .unwrap();
    let approval_id = request.approval_request_id.unwrap();
    let engine = &w.leave.approvals;
    let page = kernel::PageRequest::new(Some(10), None).unwrap();

    // The manager (the assignee) sees whose request it is, by name and employee code.
    let inbox = approvals::requests::inbox(engine, &caller(&w.manager), &page)
        .await
        .unwrap();
    assert_eq!(inbox.items.len(), 1);
    let item = &inbox.items[0];
    assert_eq!(item.subject.as_ref().unwrap().id, w.staff_employee);
    assert_eq!(item.subject.as_ref().unwrap().employee_code, "STAFF");
    assert_eq!(item.subject.as_ref().unwrap().full_name_ar, "موظف تجريبي");
    assert_eq!(
        item.subject.as_ref().unwrap().full_name_en,
        "Synthetic Employee"
    );
    assert_eq!(item.requester.as_ref().unwrap().employee_code, "STAFF");
    assert_eq!(item.assignee.as_ref().unwrap().employee_code, "MGR");

    decide(&w, &w.manager, &request, Decision::Approve).await;
    let detail = approvals::requests::get(engine, &caller(&w.staff), approval_id)
        .await
        .unwrap();
    assert_eq!(
        detail.request.requester.as_ref().unwrap().employee_code,
        "STAFF"
    );
    // Assigned to the HR role now: no person to name.
    assert!(detail.request.assignee.is_none());
    let decided = detail
        .history
        .iter()
        .find(|h| h.actor_membership_id == Some(w.manager.membership_id))
        .unwrap();
    assert_eq!(decided.actor.as_ref().unwrap().employee_code, "MGR");
    let mine = approvals::requests::list_mine(engine, &caller(&w.staff), &page)
        .await
        .unwrap();
    assert_eq!(
        mine.items[0].subject.as_ref().unwrap().employee_code,
        "STAFF"
    );

    // A member who may not see the request gets neither the request nor the names.
    let stranger = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let error = approvals::requests::get(engine, &caller(&stranger), approval_id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let inbox = approvals::requests::inbox(engine, &caller(&stranger), &page)
        .await
        .unwrap();
    assert!(inbox.items.is_empty());
}

/// T-0140 (UAT L7): a manager sees the names of HIS reporting line without
/// `people.employee.read` — never another manager's team, never another company.
#[tokio::test]
async fn a_manager_lists_only_his_own_team() {
    let w = world().await;
    let names = |team: &[kernel::EmployeeRef]| -> Vec<String> {
        team.iter().map(|e| e.employee_code.clone()).collect()
    };
    // A second manager in the same company with a report of his own.
    let other_manager = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let entity: Uuid =
        sqlx::query_scalar("SELECT legal_entity_id FROM employees WHERE tenant_id = $1 LIMIT 1")
            .bind(t)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let insert = |code: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'آخر', 'تجريبي', 'Other', 'Synthetic', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
    };
    let mgr2 = insert("MGR2").fetch_one(&mut *tx).await.unwrap();
    let report2 = insert("REP2").fetch_one(&mut *tx).await.unwrap();
    people::directory::seed_user_link(&mut tx, mgr2, other_manager.membership_id)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(mgr2)
        .bind(report2)
        .execute(&mut *tx)
        .await
        .unwrap();
    let team = people::insights::my_team(&mut tx, &w.manager)
        .await
        .unwrap();
    assert_eq!(names(&team), ["NEW", "STAFF"]);
    let team2 = people::insights::my_team(&mut tx, &other_manager)
        .await
        .unwrap();
    assert_eq!(names(&team2), ["REP2"]);
    // An employee without reports, and the owner without an employee record: nobody.
    assert!(
        people::insights::my_team(&mut tx, &w.staff)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        people::insights::my_team(&mut tx, &w.owner)
            .await
            .unwrap()
            .is_empty()
    );
    tx.commit().await.unwrap();

    // Another company: its manager sees nothing of this one (RLS + his own line only).
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let foreign = member(
        w.db.migrator(),
        w.db.app_user(),
        other,
        &[("manager", DataScope::Team)],
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    assert!(
        people::insights::my_team(&mut tx, &foreign)
            .await
            .unwrap()
            .is_empty()
    );
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn labour_law_checks_refuse_what_the_law_or_the_balance_does_not_allow() {
    let w = world().await;
    let meta = RequestMeta::default();
    let submit = |who: &Principal, input: LeaveRequestInput| {
        let leave = w.leave.clone();
        let who = *who;
        async move {
            leave::requests::submit(&leave, &caller(&who), &RequestMeta::default(), &input).await
        }
    };
    // New hire (2026-11-01): about 2.5 days earned → 5 working days is too much.
    let error = submit(
        &w.hr,
        input(
            Some(w.newbie_employee),
            "annual",
            date(2026, 12, 13),
            date(2026, 12, 17),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("leave_type_code".into(), "INSUFFICIENT_BALANCE".into())]
    );
    // An opening balance makes it possible.
    leave::balances::adjust(
        &w.leave,
        &caller(&w.hr),
        &meta,
        w.newbie_employee,
        &leave::balances::BalanceAdjustmentInput {
            leave_type_code: "annual".into(),
            days_x100: 500,
        },
    )
    .await
    .unwrap();
    submit(
        &w.hr,
        input(
            Some(w.newbie_employee),
            "annual",
            date(2026, 12, 13),
            date(2026, 12, 17),
        ),
    )
    .await
    .unwrap();
    // Overlap with a PENDING request.
    let error = submit(
        &w.hr,
        input(
            Some(w.newbie_employee),
            "exam",
            date(2026, 12, 16),
            date(2026, 12, 16),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    // Paternity is for men; hajj needs 2 years of service and 10–15 days; marriage at most 5 days.
    let checks = [
        (
            input(
                Some(w.newbie_employee),
                "paternity",
                date(2027, 1, 3),
                date(2027, 1, 3),
            ),
            "NOT_ELIGIBLE",
        ),
        (
            input(
                Some(w.newbie_employee),
                "hajj",
                date(2027, 5, 10),
                date(2027, 5, 21),
            ),
            "SERVICE_TOO_SHORT",
        ),
        (
            input(
                Some(w.staff_employee),
                "hajj",
                date(2027, 5, 10),
                date(2027, 5, 18),
            ),
            "BELOW_MIN_DAYS",
        ),
        (
            input(
                Some(w.staff_employee),
                "marriage",
                date(2027, 1, 3),
                date(2027, 1, 10),
            ),
            "ABOVE_MAX_DAYS",
        ),
        (
            input(
                Some(w.staff_employee),
                "annual",
                date(2018, 12, 1),
                date(2018, 12, 2),
            ),
            "BEFORE_HIRE_DATE",
        ),
        (
            input(
                Some(w.staff_employee),
                "annual",
                date(2027, 1, 8),
                date(2027, 1, 9),
            ),
            "NO_LEAVE_DAYS",
        ),
    ];
    for (request, expected) in checks {
        let error = submit(&w.hr, request).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed, "{expected}");
        assert_eq!(field_codes(&error)[0].1, expected);
    }
    // Hajj once per employment: the second one is refused.
    submit(
        &w.hr,
        input(
            Some(w.staff_employee),
            "hajj",
            date(2027, 5, 10),
            date(2027, 5, 21),
        ),
    )
    .await
    .unwrap();
    let error = submit(
        &w.hr,
        input(
            Some(w.staff_employee),
            "hajj",
            date(2028, 4, 20),
            date(2028, 5, 1),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(field_codes(&error)[0].1, "ALREADY_TAKEN");
    // A user without an employee record cannot ask "for myself"; an employee cannot ask for others.
    let error = submit(
        &w.owner,
        input(None, "exam", date(2027, 1, 4), date(2027, 1, 4)),
    )
    .await
    .unwrap_err();
    assert_eq!(field_codes(&error)[0].1, "NOT_LINKED");
    let error = submit(
        &w.staff,
        input(
            Some(w.newbie_employee),
            "exam",
            date(2027, 1, 4),
            date(2027, 1, 4),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

#[tokio::test]
async fn sick_leave_follows_the_tiers_and_rejection_releases_the_days() {
    let w = world().await;
    // 25 approved sick days earlier this year (history without an approval run).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT tenant_id, $2, id, code, DATE '2026-06-01', DATE '2026-06-25', 25, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'sick'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff_employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let request = leave::requests::submit(
        &w.leave,
        &caller(&w.staff),
        &RequestMeta::default(),
        &leave::requests::LeaveRequestInput {
            day_part: None,
            outside_window_reason: None,
            paper_file_ids: vec![unsent_paper(&w, &w.staff, true).await],
            event_date: None,
            ..input(None, "sick", date(2026, 12, 13), date(2026, 12, 22))
        },
    )
    .await
    .unwrap();
    assert_eq!(request.days, 10);
    assert_eq!(
        request.pay_breakdown,
        vec![
            PayTier {
                days: 5,
                pay_bp: 10_000
            },
            PayTier {
                days: 5,
                pay_bp: 7_500
            }
        ]
    );
    let sick = leave::balances::get(
        &w.leave,
        &caller(&w.staff),
        w.staff_employee,
        Some(date(2026, 12, 31)),
    )
    .await
    .unwrap()
    .items
    .into_iter()
    .find(|b| b.leave_type_code == "sick")
    .unwrap();
    assert_eq!(
        (sick.entitled_x100, sick.used_x100, sick.pending_x100),
        (12_000, 2_500, 1_000)
    );

    // The manager rejects: REJECTED after the job, nothing used.
    decide(&w, &w.manager, &request, Decision::Reject).await;
    drain(&w).await;
    assert_eq!(reload(&w, &request).await.status, LeaveStatus::Rejected);
    assert_eq!(annual(&w, w.staff_employee, &w.staff).await.used_x100, 0);

    // Another company sees nothing of it.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = leave::requests::get(&w.leave, &caller(&stranger), request.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = leave::balances::get(&w.leave, &caller(&stranger), w.staff_employee, None)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

/// T-0120: the attendance calendar port sees the public holidays (seeded on first use; T-0254 S4: once HR
/// confirmed them) and only APPROVED leave that overlaps the range.
#[tokio::test]
async fn the_attendance_calendar_sees_holidays_and_approved_leave_only() {
    use attendance::AbsenceCalendar;
    let w = world().await;
    let ymd = |y, m, d| chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let calendar = leave::calendar::LeaveCalendar;
    let (from, to) = (ymd(2026, 9, 1), ymd(2026, 9, 30));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let proposed = calendar.holidays(&mut tx, from, to).await.unwrap();
    assert!(
        !proposed.contains(&ymd(2026, 9, 23)),
        "a proposed holiday applies to nobody"
    );
    tx.commit().await.unwrap();
    let national = leave::holidays::list(&w.leave, &caller(&w.staff), 2026)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|h| h.code == "NATIONAL_DAY")
        .unwrap();
    let mut confirm = leave::holidays::HolidayInput::one_day(
        national.holiday_date,
        "NATIONAL_DAY",
        &national.name_ar,
        &national.name_en,
    );
    confirm.status = Some(leave::holidays::HolidayStatus::Confirmed);
    leave::holidays::update(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        national.id,
        &confirm,
    )
    .await
    .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let holidays = calendar.holidays(&mut tx, from, to).await.unwrap();
    assert!(holidays.contains(&ymd(2026, 9, 23)), "National Day");
    for (status, start, end) in [
        ("APPROVED", ymd(2026, 10, 30), ymd(2026, 11, 2)),
        ("PENDING", ymd(2026, 11, 10), ymd(2026, 11, 11)),
        ("APPROVED", ymd(2026, 12, 20), ymd(2026, 12, 21)),
    ] {
        sqlx::query(
            "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
             end_date, days, pay_breakdown, status, decided_at) \
             SELECT tenant_id, $2, id, code, $3, $4, 2, '[]', $5, CASE WHEN $5 = 'PENDING' THEN NULL ELSE now() END \
             FROM leave_types WHERE tenant_id = $1 AND code = 'annual' LIMIT 1",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.staff_employee)
        .bind(start)
        .bind(end)
        .bind(status)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    let spans = calendar
        .approved_leave(
            &mut tx,
            &[w.staff_employee, w.newbie_employee],
            ymd(2026, 11, 1),
            ymd(2026, 11, 30),
        )
        .await
        .unwrap();
    // T-0149: the request that waits is a separate answer, and only inside the range.
    let pending = calendar
        .pending_leave(
            &mut tx,
            &[w.staff_employee, w.newbie_employee],
            ymd(2026, 11, 11),
            ymd(2026, 11, 30),
        )
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(
        (pending[0].employee_id, pending[0].start, pending[0].end),
        (w.staff_employee, ymd(2026, 11, 10), ymd(2026, 11, 11))
    );
    assert_eq!(pending[0].leave_type_code, "annual");
    let later = calendar
        .pending_leave(
            &mut tx,
            &[w.staff_employee],
            ymd(2026, 11, 12),
            ymd(2026, 12, 31),
        )
        .await
        .unwrap();
    assert_eq!(later, vec![]);
    tx.commit().await.unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(
        (
            spans[0].employee_id,
            spans[0].start,
            spans[0].leave_type_code.as_str()
        ),
        (w.staff_employee, ymd(2026, 10, 30), "annual")
    );
    w.db.drop_database().await;
}

// --- T-0221: taking back an approved leave ----------------------------------------------------------

fn coded(field: &str, code: &str) -> (String, String) {
    (field.to_owned(), code.to_owned())
}

/// Payroll with one run of December 2026 in a given state (the real one is tested in payroll).
struct December(LeavePayRunStatus);

impl attendance::PayrollLocks for December {
    fn locked<'a>(
        &'a self,
        _tx: &'a mut db::TenantTx,
        _legal_entities: &'a [Uuid],
        _from: chrono::NaiveDate,
        _to: chrono::NaiveDate,
    ) -> attendance::CalendarFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }
}

impl PayRuns for December {
    fn with_days_of<'a>(
        &'a self,
        _: &'a mut db::TenantTx,
        days: LeaveDays<'a>,
        _: bool,
    ) -> PayRunsFuture<'a> {
        let run = LeavePayRun {
            run_id: Uuid::nil(),
            legal_entity_id: days.legal_entities[0],
            period_start: date(2026, 12, 1),
            period_end: date(2026, 12, 31),
            status: self.0,
        };
        Box::pin(async move { Ok(vec![run]) })
    }
}

/// Nobody has a final settlement (the real ones are tested in eos).
struct NoSettlements;

impl leave::cancel::Settlements for NoSettlements {
    fn sent_to<'a>(
        &'a self,
        _: &'a mut db::TenantTx,
        _: Uuid,
        _: bool,
    ) -> leave::cancel::SettledFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

fn with_december(w: &World, status: LeavePayRunStatus) -> Leave {
    w.leave
        .clone()
        .with_pay_runs(Arc::new(December(status)))
        .with_settlements(Arc::new(NoSettlements))
}

fn because(reason: &str) -> CancelLeaveInput {
    CancelLeaveInput {
        reason: reason.into(),
    }
}

/// An approved leave as imported history has it: no approval run, its days in no balance.
async fn imported(w: &World, employee: Uuid, code: &str, start: CivilDate, days: i32) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT tenant_id, $2, id, code, $4, $4 + $5 - 1, $5, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = $3 LIMIT 1 RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(start.as_naive())
    .bind(days)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn balances_on(w: &World, day: CivilDate) -> Vec<LeaveBalance> {
    leave::balances::get(&w.leave, &caller(&w.hr), w.staff_employee, Some(day))
        .await
        .unwrap()
        .items
}

async fn leave_days(w: &World) -> usize {
    use attendance::AbsenceCalendar;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let spans = leave::calendar::LeaveCalendar
        .approved_leave(
            &mut tx,
            &[w.staff_employee],
            date(2026, 1, 1).as_naive(),
            date(2027, 12, 31).as_naive(),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    spans.len()
}

/// A leave over the new year, and over the end of a service year with its carry-over cap: every
/// number goes back to what it was, on days before and after it, and pressing twice does it once.
#[tokio::test]
async fn an_approved_leave_is_taken_back_exactly_and_once() {
    let w = world().await;
    let meta = RequestMeta::default();
    let leave = with_december(&w, LeavePayRunStatus::Calculated);
    let days_checked = [date(2026, 12, 11), date(2027, 1, 1), date(2027, 6, 30)];
    let mut before = Vec::new();
    for day in days_checked {
        before.push(balances_on(&w, day).await);
    }
    let over_new_year = input(None, "annual", date(2026, 12, 27), date(2027, 1, 7));
    let request = leave::requests::submit(&leave, &caller(&w.staff), &meta, &over_new_year)
        .await
        .unwrap();
    // Waiting: it is cancelled in its approval, not here.
    let error = leave::cancel::preview(&leave, &caller(&w.hr), request.id)
        .await
        .unwrap_err();
    assert_eq!(field_codes(&error), [coded("status", "NOT_APPROVED")]);
    decide(&w, &w.manager, &request, Decision::Approve).await;
    decide(&w, &w.hr, &request, Decision::Approve).await;
    drain(&w).await;
    let approved = reload(&w, &request).await;
    assert_eq!(approved.status, LeaveStatus::Approved);
    assert_eq!(approved.cancellation, None);
    let used = annual(&w, w.staff_employee, &w.hr).await;
    let days_x100 = i64::from(request.days) * 100;
    assert_eq!((used.used_x100, leave_days(&w).await), (days_x100, 1));

    // The preview says what will happen and changes nothing.
    let seen = leave::cancel::preview(&leave, &caller(&w.hr), request.id)
        .await
        .unwrap();
    let balance = seen.balance.unwrap();
    assert_eq!((seen.days, seen.refusal), (request.days, None));
    assert_eq!(balance.available_before_x100, used.available_x100);
    assert_eq!(
        balance.available_after_x100,
        used.available_x100 + days_x100
    );
    assert_eq!(seen.pay_runs.len(), 1);
    assert_eq!(reload(&w, &request).await, approved);
    assert_eq!(annual(&w, w.staff_employee, &w.hr).await, used);

    let why = because("  Entered for the wrong person  ");
    let gone = leave::cancel::cancel(&leave, &caller(&w.hr), &meta, request.id, &why)
        .await
        .unwrap();
    assert_eq!(gone.status, LeaveStatus::Cancelled);
    assert_eq!(gone.decided_at, approved.decided_at);
    let cancellation = gone.cancellation.clone().unwrap();
    assert_eq!(cancellation.reason, "Entered for the wrong person");
    // T-0230: the request says so too, and stays approved; an engine that nobody told says nothing.
    let approval = request.approval_request_id.unwrap();
    let plain = leave.approvals.clone();
    let told = plain
        .clone()
        .with_taken_back(Arc::new(leave::cancel::TakenBackLeaves));
    for (engine, at) in [(told, Some(cancellation.cancelled_at)), (plain, None)] {
        let seen = approvals::requests::get(&engine, &caller(&w.hr), approval)
            .await
            .unwrap()
            .request;
        assert_eq!(seen.status, approvals::requests::RequestStatus::Approved);
        assert_eq!(seen.taken_back_at, at);
    }
    assert_eq!(cancellation.cancelled_by_membership_id, w.hr.membership_id);

    // Pressed again, also with other words: the first one counts.
    let again = leave::cancel::cancel(
        &leave,
        &caller(&w.owner),
        &meta,
        request.id,
        &because("Another reason altogether"),
    )
    .await
    .unwrap();
    assert_eq!(again, gone);
    drain(&w).await;
    for (day, before) in days_checked.into_iter().zip(before) {
        assert_eq!(balances_on(&w, day).await, before);
    }
    assert_eq!(leave_days(&w).await, 0);

    // One notice and one audit row, without the reason; the open tasks of the leave and of its request
    // are ended by the task engine.
    let admin = w.db.admin_pool().await;
    let notices: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT recipient_membership_id, params::text FROM notifications WHERE kind = 'LEAVE_CANCELLED'",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(
        notices,
        [(
            w.staff.membership_id,
            r#"{"due_date": "2026-12-27"}"#.to_owned()
        )]
    );
    let audits: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE action = 'leave.request.cancel_approved'",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0]["balance_returned_x100"], json!(days_x100));
    assert!(!audits[0].to_string().contains("wrong person"));
    // The approval was applied once, with its own audit row in that transaction (T-0223).
    let decided: Vec<(String, String)> = sqlx::query_as(
        "SELECT before_data ->> 'status', after_data ->> 'status' FROM audit_events \
         WHERE action = 'leave.request.decide' AND entity_id = $1",
    )
    .bind(request.id)
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(decided, [("PENDING".to_owned(), "APPROVED".to_owned())]);
    let ended: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT payload FROM outbox_events WHERE event_type = 'record.state_changed' ORDER BY payload->>'record_type'",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    let record = |kind: &str, id: Uuid| json!({"record_type": kind, "record_id": id, "state": "CANCELLED", "cancelled": true});
    assert_eq!(
        ended,
        [
            record("LEAVE_REQUEST", request.id),
            record("REQUEST", request.approval_request_id.unwrap())
        ]
    );
    admin.close().await;

    // The database keeps it: neither approved again nor taken back a second time.
    for statement in [
        "UPDATE leave_requests SET status = 'APPROVED' WHERE id = $1",
        "UPDATE leave_requests SET cancel_reason = 'Another reason' WHERE id = $1",
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(statement)
            .bind(request.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        let code = error.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("23514"), "{statement}");
    }
    // The same days are free again.
    leave::requests::submit(&leave, &caller(&w.staff), &meta, &over_new_year)
        .await
        .unwrap();
    w.db.drop_database().await;
}

/// Two people press at the same moment: one cancelling, the same answer for both.
#[tokio::test]
async fn two_cancellings_at_once_return_the_days_once() {
    let w = world().await;
    let meta = RequestMeta::default();
    let leave = with_december(&w, LeavePayRunStatus::Reviewed);
    let id = imported(&w, w.staff_employee, "annual", date(2026, 12, 13), 2).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, used_x100) VALUES ($1, $2, 'annual', 700)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff_employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let why = because("Entered by mistake");
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let (first, second) = tokio::join!(
        leave::cancel::cancel(&leave, &hr, &meta, id, &why),
        leave::cancel::cancel(&leave, &owner, &meta, id, &why)
    );
    assert_eq!(first.unwrap(), second.unwrap());
    assert_eq!(annual(&w, w.staff_employee, &w.hr).await.used_x100, 500);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_approved_leave_is_not_taken_back_by_the_wrong_person_or_too_late() {
    let w = world().await;
    let meta = RequestMeta::default();
    let open = with_december(&w, LeavePayRunStatus::Approved);
    let why = because("Entered by mistake");
    let sick = imported(&w, w.staff_employee, "sick", date(2026, 12, 6), 3).await;
    let try_as = async |leave: &Leave, who: &Principal, id: Uuid, why: &CancelLeaveInput| {
        leave::cancel::cancel(leave, &caller(who), &meta, id, why)
            .await
            .unwrap_err()
    };
    // The employee himself and his manager have no right to it, also not to look.
    for who in [&w.staff, &w.manager] {
        assert_eq!(
            try_as(&open, who, sick, &why).await.code,
            ErrorCode::Forbidden
        );
        let error = leave::cancel::preview(&open, &caller(who), sick)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    for (who, id) in [(&w.hr, Uuid::now_v7()), (&stranger(&w).await, sick)] {
        assert_eq!(try_as(&open, who, id, &why).await.code, ErrorCode::NotFound);
    }
    let error = try_as(&open, &w.hr, sick, &because("  short  ")).await;
    assert_eq!(field_codes(&error), [coded("reason", "LENGTH")]);

    // HR does not take back his own leave; somebody else does.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.newbie_employee, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let own = imported(&w, w.newbie_employee, "unpaid", date(2026, 12, 6), 1).await;
    let error = try_as(&open, &w.hr, own, &why).await;
    assert_eq!(
        field_codes(&error),
        [coded("leave_request_id", "OWN_LEAVE")]
    );
    leave::cancel::cancel(&open, &caller(&w.owner), &meta, own, &why)
        .await
        .unwrap();

    // A locked month: the preview says it, the cancelling refuses it. Without payroll: no answer.
    let locked = with_december(&w, LeavePayRunStatus::Locked);
    let seen = leave::cancel::preview(&locked, &caller(&w.hr), sick)
        .await
        .unwrap();
    assert_eq!(seen.refusal, Some(LeaveCancellationRefusal::PayrollLocked));
    let error = try_as(&locked, &w.hr, sick, &why).await;
    assert_eq!(
        (error.code, field_codes(&error)),
        (
            ErrorCode::Conflict,
            vec![coded("pay_run", "PAYROLL_LOCKED")]
        )
    );
    assert_eq!(
        try_as(&w.leave, &w.hr, sick, &why).await.code,
        ErrorCode::Internal
    );

    // Sick days come back to their tiers, which are counted from the approved requests.
    let seen = leave::cancel::preview(&open, &caller(&w.hr), sick)
        .await
        .unwrap();
    let balance = seen.balance.unwrap();
    assert_eq!(
        balance.available_after_x100 - balance.available_before_x100,
        300
    );
    leave::cancel::cancel(&open, &caller(&w.hr), &meta, sick, &why)
        .await
        .unwrap();

    // Imported days that are in no balance are not given back to one.
    let history = imported(&w, w.staff_employee, "annual", date(2026, 12, 1), 2).await;
    let error = try_as(&open, &w.hr, history, &why).await;
    assert_eq!(field_codes(&error), [coded("balance", "DAYS_NOT_COUNTED")]);
    w.db.drop_database().await;
}

/// A file's name as a phone or a clinic gives it: it tells what nobody but HR may learn.
const PAPER_NAME: &str = "synthetic-diagnosis-5d1c.pdf";

/// A file `by` sent before his request, as the files module stores it, checked or not.
async fn unsent_paper(w: &World, by: &Principal, clean: bool) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id) VALUES ($1, 'unsent', gen_random_uuid(), $2, 'application/pdf', 10, \
         sha256('synthetic'::bytea), $3) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(PAPER_NAME)
    .bind(by.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    move_file(w, id, "QUARANTINED").await;
    if clean {
        move_file(w, id, "CLEAN").await;
    }
    id
}

async fn move_file(w: &World, id: Uuid, status: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE files SET status = $3, uploaded_at = now(), scanned_at = now(), scanner = 'test' \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(id)
    .bind(status)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// What the files module is told when `who` wants to do `action` with the paper of a request.
async fn paper_right(
    w: &World,
    who: &Principal,
    request: Uuid,
    action: FileAction,
) -> Result<(), ErrorCode> {
    let mut tx = w.db.app_user().begin_tenant(&who.tenant).await.unwrap();
    LeavePapers
        .authorize(&mut tx, &caller(who), request, action)
        .await
        .map_err(|error| error.code)
}

/// T-0208: sick leave of more than two days needs a paper. The manager who approves it learns that it
/// is there and nothing else; the employee and HR open it.
#[tokio::test]
async fn a_medical_paper_is_required_and_its_manager_sees_only_that_it_is_there() {
    let w = world().await;
    let meta = RequestMeta::default();
    let sick = leave::types::list(&w.leave, &caller(&w.hr))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.code == "sick")
        .unwrap();
    // T-0229: a company that starts now asks for the paper of every sick leave, and nobody has to be asked.
    assert_eq!(sick.paper_after_days, Some(0));
    assert!(!sick.paper_choice_open);
    let version = |paper_after_days| leave::types::LeaveTypeVersionInput {
        half_day_allowed: None,
        request_max_past_days: None,
        request_max_future_days: None,
        effective_from: date(2026, 12, 1),
        name_ar: sick.name_ar.clone(),
        name_en: sick.name_en.clone(),
        enabled: true,
        balance_rule: sick.balance_rule,
        day_count: sick.day_count,
        annual_days: None,
        annual_days_after: None,
        threshold_years: None,
        pay_tiers: sick.pay_tiers.clone(),
        pay_bp: sick.pay_bp,
        min_days: sick.min_days,
        max_days: sick.max_days,
        once_per_employment: sick.once_per_employment,
        min_service_days: sick.min_service_days,
        gender: None,
        paper_after_days,
        event_rule: None,
        event_window_days: None,
        self_service: None,
        private: None,
        min_notice_days: None,
        law_ref: None,
        max_days_per_year: None,
        audience: None,
    };
    let hr = caller(&w.hr);
    let error = leave::types::create_version(&w.leave, &hr, &meta, "sick", &version(Some(367)))
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("paper_after_days".to_owned(), "OUT_OF_RANGE".to_owned())]
    );
    let changed = leave::types::create_version(&w.leave, &hr, &meta, "sick", &version(Some(2)))
        .await
        .unwrap();
    assert_eq!(changed.paper_after_days, Some(2));

    let staff = caller(&w.staff);
    for (last, required) in [(21, false), (22, true)] {
        let count = leave::requests::day_count(
            &w.leave,
            &staff,
            "sick",
            date(2026, 12, 20),
            date(2026, 12, last),
            None,
        )
        .await
        .unwrap();
        assert_eq!(count.paper_required, required, "until {last}");
    }
    // Two days: none needed, and the answer says nothing about a paper.
    let short = input(None, "sick", date(2026, 12, 14), date(2026, 12, 15));
    let short = leave::requests::submit(&w.leave, &staff, &meta, &short)
        .await
        .unwrap();
    assert_eq!(short.paper, None);

    let mut long = input(None, "sick", date(2026, 12, 20), date(2026, 12, 22));
    let error = leave::requests::submit(&w.leave, &staff, &meta, &long)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("paper_file_ids".to_owned(), "REQUIRED".to_owned())]
    );
    // Somebody else's file does not count, and nothing is sent.
    let paper = unsent_paper(&w, &w.staff, false).await;
    long.paper_file_ids = vec![paper, unsent_paper(&w, &w.manager, true).await];
    let error = leave::requests::submit(&w.leave, &staff, &meta, &long)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("paper_file_ids[1]".to_owned(), "NOT_FOUND".to_owned())]
    );
    long.paper_file_ids = vec![paper];
    let request = leave::requests::submit(&w.leave, &staff, &meta, &long)
        .await
        .unwrap();
    assert_eq!(request.paper, Some(LeavePaper::BeingChecked));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let owner: (String, Uuid) =
        sqlx::query_as("SELECT owner_type, owner_id FROM files WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(paper)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    drop(tx);
    assert_eq!(owner, (PAPER_OWNER_TYPE.to_owned(), request.id));

    // The manager: it is there, in the request and in the list. No name, no file, no change.
    let seen = leave::requests::get(&w.leave, &caller(&w.manager), request.id)
        .await
        .unwrap();
    assert_eq!(seen.paper, Some(LeavePaper::BeingChecked));
    move_file(&w, paper, "CLEAN").await;
    let filter = leave::requests::RequestFilter {
        employee_id: Some(w.staff_employee),
        status: None,
    };
    let page = kernel::PageRequest {
        limit: 50,
        cursor: None,
    };
    let listed = leave::requests::list(&w.leave, &caller(&w.manager), &filter, &page)
        .await
        .unwrap();
    let papers: Vec<_> = listed.items.iter().map(|one| (one.id, one.paper)).collect();
    assert_eq!(
        papers,
        [(request.id, Some(LeavePaper::Attached)), (short.id, None)]
    );
    assert!(!serde_json::to_string(&listed).unwrap().contains(PAPER_NAME));
    for action in [
        FileAction::Open,
        FileAction::CheckAgain,
        FileAction::Attach,
        FileAction::Remove,
    ] {
        let manager = paper_right(&w, &w.manager, request.id, action).await;
        assert_eq!(manager, Err(ErrorCode::Forbidden), "{action:?}");
        let hr = paper_right(&w, &w.hr, request.id, action).await;
        assert_eq!(hr, Ok(()), "{action:?}");
        // Another company finds nothing.
        let other = paper_right(&w, &stranger(&w).await, request.id, action).await;
        assert_eq!(other, Err(ErrorCode::NotFound), "{action:?}");
    }
    // The employee opens his own and may add one, but does not take one back.
    for (action, right) in [
        (FileAction::Open, Ok(())),
        (FileAction::Attach, Ok(())),
        (FileAction::Remove, Err(ErrorCode::Forbidden)),
    ] {
        assert_eq!(
            paper_right(&w, &w.staff, request.id, action).await,
            right,
            "{action:?}"
        );
    }
    // q497-2: HR takes no paper off his own leave; a colleague of HR does.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.newbie_employee, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let own = imported(&w, w.newbie_employee, "sick", date(2026, 12, 6), 1).await;
    for (who, action, right) in [
        (&w.hr, FileAction::Open, Ok(())),
        (&w.hr, FileAction::Attach, Ok(())),
        (&w.hr, FileAction::Remove, Err(ErrorCode::Forbidden)),
        (&w.owner, FileAction::Remove, Ok(())),
    ] {
        assert_eq!(paper_right(&w, who, own, action).await, right, "{action:?}");
    }
    // A colleague who may not see the leave does not learn that it exists.
    let colleague = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    assert_eq!(
        paper_right(&w, &colleague, request.id, FileAction::Open).await,
        Err(ErrorCode::NotFound)
    );

    // Refused: the paper stays with the request and no longer changes.
    decide(&w, &w.manager, &request, Decision::Reject).await;
    drain(&w).await;
    assert_eq!(reload(&w, &request).await.status, LeaveStatus::Rejected);
    assert_eq!(reload(&w, &request).await.paper, Some(LeavePaper::Attached));
    for (who, action, right) in [
        (&w.hr, FileAction::Open, Ok(())),
        (&w.staff, FileAction::Attach, Err(ErrorCode::Conflict)),
        (&w.hr, FileAction::Remove, Err(ErrorCode::Conflict)),
    ] {
        assert_eq!(
            paper_right(&w, who, request.id, action).await,
            right,
            "{action:?}"
        );
    }

    // The name is in no trail, event, job or notice.
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    for table in [
        "leave_requests",
        "approval_requests",
        "audit_events",
        "outbox_events",
        "jobs",
        "notifications",
    ] {
        // Audited: `table` is one of the constant names above.
        let found: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} t WHERE t::text LIKE '%' || $1 || '%'"
        )))
        .bind(PAPER_NAME)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(found, 0, "the paper's name is in {table}");
    }
    drop(tx);
    w.db.drop_database().await;
}

async fn stranger(w: &World) -> Principal {
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await
}

/// T-0228: the tiers count in a year that starts with the first sick leave. A request over its end is
/// split, the balance names the year, and a leave taken back moves its start for what comes later.
#[tokio::test]
async fn sick_days_count_in_the_year_of_the_first_sick_leave() {
    let w = world().await;
    let first = imported(&w, w.staff_employee, "sick", date(2026, 1, 10), 10).await;
    imported(&w, w.staff_employee, "sick", date(2026, 11, 1), 40).await;
    let request = leave::requests::submit(
        &w.leave,
        &caller(&w.staff),
        &RequestMeta::default(),
        &LeaveRequestInput {
            day_part: None,
            outside_window_reason: None,
            paper_file_ids: vec![unsent_paper(&w, &w.staff, true).await],
            event_date: None,
            ..input(None, "sick", date(2027, 1, 5), date(2027, 1, 14))
        },
    )
    .await
    .unwrap();
    let tier = |days, pay_bp| PayTier { days, pay_bp };
    // 5–9 January are days 51–55 of the first year, 10–14 January open the second one.
    assert_eq!(request.pay_breakdown, vec![tier(5, 10_000), tier(5, 7_500)]);
    let sick_on = async |day| {
        balances_on(&w, day)
            .await
            .into_iter()
            .find(|balance| balance.leave_type_code == "sick")
            .unwrap()
    };
    let old = sick_on(date(2026, 12, 31)).await;
    let year = old.sick_year.unwrap();
    assert_eq!(
        (year.first_day, year.last_day),
        (date(2026, 1, 10), date(2027, 1, 9))
    );
    assert_eq!((old.used_x100, old.pending_x100), (5_000, 0));
    let new = sick_on(date(2027, 1, 12)).await;
    assert_eq!(new.sick_year.unwrap().first_day, date(2027, 1, 10));
    assert_eq!((new.used_x100, new.pending_x100), (0, 500));
    let none = sick_on(date(2026, 1, 9)).await;
    assert_eq!((none.sick_year, none.available_x100), (None, 12_000));

    // Without the leave of January the year starts on 1 November: all ten days are in it, places 41–50.
    let open = with_december(&w, LeavePayRunStatus::Calculated);
    let why = because("Entered by mistake");
    leave::cancel::cancel(&open, &caller(&w.hr), &RequestMeta::default(), first, &why)
        .await
        .unwrap();
    let seen = leave::requests::get(&w.leave, &caller(&w.staff), request.id)
        .await
        .unwrap();
    assert_eq!(seen.pay_breakdown, vec![tier(10, 7_500)]);
    let year = sick_on(date(2027, 1, 12)).await.sick_year.unwrap();
    assert_eq!(year.first_day, date(2026, 11, 1));
    w.db.drop_database().await;
}

// --- T-0178 slice 1: statutory types, event date, floor, private types ----------------------------------------------

fn with_event(mut request: LeaveRequestInput, event: CivilDate) -> LeaveRequestInput {
    request.event_date = Some(event);
    request
}

fn plus(day: CivilDate, days: i64) -> CivilDate {
    CivilDate::from_naive(day.as_naive() + chrono::Duration::days(days))
}

/// A user for the FEMALE new hire, who had none (an employee who asks for herself).
async fn newbie_user(w: &World) -> Principal {
    let her = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.newbie_employee, her.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    her
}

/// TC-ML-02 through the API: HR grants maternity from 4 weeks before the expected birth, the birth comes 3 weeks
/// late, and the unpaid extension holds the month plus the 7 days the mandatory weeks lack.
#[tokio::test]
async fn maternity_follows_the_law_and_its_extension_adds_the_days_a_late_birth_takes() {
    let w = world().await;
    let meta = RequestMeta::default();
    let hr = caller(&w.hr);
    let maternity = leave::types::list(&w.leave, &hr)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.code == "maternity")
        .unwrap();
    // The page shows the law's line.
    assert_eq!(
        (
            maternity.max_days,
            maternity.pay_bp,
            maternity.gender.as_deref()
        ),
        (Some(84), 10_000, Some("FEMALE"))
    );
    assert_eq!(maternity.law_ref.as_deref(), Some("Art. 151(1)"));
    assert_eq!(maternity.event_rule, leave::law::EventRule::Required);
    assert_eq!(maternity.origin, leave::law::LeaveOrigin::Statutory);
    assert_eq!(maternity.floor.as_ref().unwrap().max_days, Some(84));
    assert_eq!(maternity.effective_from, date(2025, 2, 19));

    let expected = date(2027, 2, 1);
    let her = Some(w.newbie_employee);
    let submit = |request: LeaveRequestInput| {
        let leave = w.leave.clone();
        let hr = w.hr;
        async move { leave::requests::submit(&leave, &caller(&hr), &meta, &request).await }
    };
    let without = input(her, "maternity", plus(expected, -28), plus(expected, 55));
    let error = submit(without.clone()).await.unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("event_date".to_owned(), "REQUIRED".to_owned())]
    );
    let early = input(her, "maternity", plus(expected, -29), plus(expected, 54));
    let error = submit(with_event(early, expected)).await.unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("start_date".to_owned(), "TOO_EARLY".to_owned())]
    );
    let short = input(her, "maternity", plus(expected, -28), plus(expected, 40));
    let error = submit(with_event(short, expected)).await.unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("end_date".to_owned(), "MANDATORY_AFTER_BIRTH".to_owned())]
    );
    // The day count says the same before anything is sent.
    let error = leave::requests::day_count(
        &w.leave,
        &hr,
        "maternity",
        plus(expected, -29),
        plus(expected, 54),
        Some(expected),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("start_date".to_owned(), "TOO_EARLY".to_owned())]
    );
    // A medical certificate goes with every maternity leave (R-ML-01).
    let mut granted = with_event(without, expected);
    let error = submit(granted.clone()).await.unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("paper_file_ids".to_owned(), "REQUIRED".to_owned())]
    );
    granted.paper_file_ids = vec![unsent_paper(&w, &w.hr, true).await];
    let granted = submit(granted).await.unwrap();
    assert_eq!(granted.days, 84);
    assert_eq!(granted.event_date, Some(expected));
    assert_eq!(
        granted.pay_breakdown,
        [PayTier {
            days: 84,
            pay_bp: 10_000
        }]
    );
    assert!(granted.warnings.is_empty());

    // The birth at E+21: 35 paid days left after it, 7 short of the mandatory 6 weeks.
    let birth = plus(expected, 21);
    let after = plus(expected, 56);
    let too_long = input(her, "maternity_unpaid", after, plus(after, 37));
    let error = submit(with_event(too_long, birth)).await.unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("end_date".to_owned(), "ABOVE_MAX_DAYS".to_owned())]
    );
    let extension = input(her, "maternity_unpaid", after, plus(after, 36));
    let extension = submit(with_event(extension, birth)).await.unwrap();
    assert_eq!(extension.days, 37);
    assert_eq!(
        extension.pay_breakdown,
        [PayTier {
            days: 37,
            pay_bp: 0
        }]
    );
    // Newborn care starts the day after the extension, never in a gap.
    let gap = input(her, "newborn_care", plus(after, 38), plus(after, 67));
    let error = submit(with_event(gap, birth)).await.unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("start_date".to_owned(), "NOT_AFTER_PREVIOUS".to_owned())]
    );
    // The extension is a woman's leave.
    let staff_care = input(Some(w.staff_employee), "maternity_unpaid", after, after);
    let error = submit(with_event(staff_care, birth)).await.unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("leave_type_code".to_owned(), "NOT_ELIGIBLE".to_owned())]
    );
}

/// R2 + R9: paternity lies within the 7 days from the birth; a statutory type cannot be lowered below the law.
#[tokio::test]
async fn paternity_keeps_its_window_and_a_statutory_type_is_not_lowered() {
    let w = world().await;
    let meta = RequestMeta::default();
    let staff = caller(&w.staff);
    let birth = date(2026, 12, 20);
    let late = with_event(
        input(None, "paternity", plus(birth, 5), plus(birth, 7)),
        birth,
    );
    let error = leave::requests::submit(&w.leave, &staff, &meta, &late)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("end_date".to_owned(), "OUTSIDE_EVENT_WINDOW".to_owned())]
    );
    let in_time = with_event(input(None, "paternity", birth, plus(birth, 2)), birth);
    let request = leave::requests::submit(&w.leave, &staff, &meta, &in_time)
        .await
        .unwrap();
    assert_eq!((request.days, request.event_date), (3, Some(birth)));
    // The owner of the leave reads it as it is.
    assert_eq!(reload(&w, &request).await.leave_type_code, "paternity");

    let hr = caller(&w.hr);
    let sibling = leave::types::list(&w.leave, &hr)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.code == "bereavement_sibling")
        .unwrap();
    let version = |max_days| leave::types::LeaveTypeVersionInput {
        half_day_allowed: None,
        request_max_past_days: None,
        request_max_future_days: None,
        effective_from: date(2027, 1, 1),
        name_ar: sibling.name_ar.clone(),
        name_en: sibling.name_en.clone(),
        enabled: true,
        balance_rule: sibling.balance_rule,
        day_count: sibling.day_count,
        annual_days: None,
        annual_days_after: None,
        threshold_years: None,
        pay_tiers: None,
        pay_bp: sibling.pay_bp,
        min_days: None,
        max_days: Some(max_days),
        once_per_employment: false,
        min_service_days: 0,
        gender: None,
        paper_after_days: None,
        event_rule: None,
        event_window_days: None,
        self_service: None,
        private: None,
        min_notice_days: None,
        law_ref: None,
        max_days_per_year: None,
        audience: None,
    };
    let error =
        leave::types::create_version(&w.leave, &hr, &meta, "bereavement_sibling", &version(2))
            .await
            .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("max_days".to_owned(), "BELOW_STATUTORY_MINIMUM".to_owned())]
    );
    let mut paid_less = version(3);
    paid_less.pay_bp = 5_000;
    paid_less.enabled = false;
    let error =
        leave::types::create_version(&w.leave, &hr, &meta, "bereavement_sibling", &paid_less)
            .await
            .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [
            ("enabled".to_owned(), "BELOW_STATUTORY_MINIMUM".to_owned()),
            ("pay_bp".to_owned(), "BELOW_STATUTORY_MINIMUM".to_owned())
        ]
    );
    // More is allowed, and the fields not sent are kept from the version before.
    let more =
        leave::types::create_version(&w.leave, &hr, &meta, "bereavement_sibling", &version(4))
            .await
            .unwrap();
    assert_eq!(more.max_days, Some(4));
    assert_eq!(more.event_rule, leave::law::EventRule::Required);
    assert_eq!(more.law_ref.as_deref(), Some("Art. 113"));
    assert_eq!(more.floor.unwrap().max_days, Some(3));
}

/// R6 + R8: only HR records an Iddah leave; outside her and HR it is "Leave" without its note, also for the manager
/// who approves it (s592-1).
#[tokio::test]
async fn iddah_is_recorded_by_hr_and_its_manager_sees_only_leave() {
    let w = world().await;
    let meta = RequestMeta::default();
    let her = newbie_user(&w).await;
    // She is offered maternity, not Iddah; the staff member neither.
    let mine = leave::requests::me(&w.leave, &caller(&her)).await.unwrap();
    let offered: Vec<&str> = mine
        .requestable_types
        .iter()
        .map(|t| t.code.as_str())
        .collect();
    assert!(offered.contains(&"maternity") && offered.contains(&"annual"));
    assert!(!offered.iter().any(|code| code.starts_with("iddah")));
    let his = leave::requests::me(&w.leave, &caller(&w.staff))
        .await
        .unwrap();
    let offered: Vec<&str> = his
        .requestable_types
        .iter()
        .map(|t| t.code.as_str())
        .collect();
    assert!(offered.contains(&"paternity") && !offered.contains(&"maternity"));
    assert!(
        offered.contains(&"hajj"),
        "two years of service: the staff member has them"
    );
    let offered_to_her: Vec<&str> = mine
        .requestable_types
        .iter()
        .map(|t| t.code.as_str())
        .collect();
    assert!(!offered_to_her.contains(&"hajj"), "she started last month");
    let hr_me = leave::requests::me(&w.leave, &caller(&w.owner))
        .await
        .unwrap();
    assert!(
        hr_me.requestable_types.is_empty(),
        "no employee: nothing to ask for"
    );

    let death = date(2026, 12, 1);
    let iddah = with_event(input(None, "iddah", death, plus(death, 129)), death);
    let error = leave::requests::submit(&w.leave, &caller(&her), &meta, &iddah)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("leave_type_code".to_owned(), "HR_ONLY".to_owned())]
    );
    let mut for_her = iddah.clone();
    for_her.employee_id = Some(w.newbie_employee);
    for_her.start_date = plus(death, 1);
    let error = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &for_her)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("start_date".to_owned(), "NOT_EVENT_DATE".to_owned())]
    );
    for_her.start_date = death;
    for_her.note = Some("synthetic private reason".into());
    let request = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &for_her)
        .await
        .unwrap();
    assert_eq!(
        (request.leave_type_code.as_str(), request.days),
        ("iddah", 130)
    );

    // The manager: in the list, in the request and in the approval request, "Leave" only.
    let manager = caller(&w.manager);
    let listed = leave::requests::list(
        &w.leave,
        &manager,
        &leave::requests::RequestFilter {
            employee_id: Some(w.newbie_employee),
            status: None,
        },
        &kernel::PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    let seen = listed
        .items
        .iter()
        .find(|one| one.id == request.id)
        .unwrap();
    assert_eq!(seen.leave_type_code, "private");
    assert_eq!((seen.leave_type_id, seen.event_date), (Uuid::nil(), None));
    assert_eq!(seen.note, None, "the note may tell the private reason");
    assert_eq!(
        (seen.start_date, seen.days),
        (death, 130),
        "the approver sees dates and days"
    );
    let got = leave::requests::get(&w.leave, &manager, request.id)
        .await
        .unwrap();
    assert_eq!(got.leave_type_code, "private");
    assert_eq!(got.note, None);
    let approval = approvals::requests::get(
        &w.leave.approvals,
        &manager,
        request.approval_request_id.unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(approval.request.facts["leave_type_code"], json!("private"));
    // She and HR see the type.
    for who in [&her, &w.hr] {
        let got = leave::requests::get(&w.leave, &caller(who), request.id)
            .await
            .unwrap();
        assert_eq!(
            (
                got.leave_type_code.as_str(),
                got.event_date,
                got.note.as_deref()
            ),
            ("iddah", Some(death), Some("synthetic private reason"))
        );
    }
    // Approved, the Today board of everyone says "Leave" too. HR sent it, and the requester never decides it
    // (approvals spec §6): another HR admin, there before the HR step starts, takes it.
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    decide(&w, &w.manager, &request, Decision::Approve).await;
    decide(&w, &other_hr, &request, Decision::Approve).await;
    drain(&w).await;
    assert_eq!(reload(&w, &request).await.status, LeaveStatus::Approved);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let away = leave::absences::overlapping(&mut tx, None, death.as_naive(), death.as_naive())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        away.iter()
            .map(|one| one.leave_type_code.as_str())
            .collect::<Vec<_>>(),
        ["private"]
    );
    // The unpaid extension follows the Iddah of the same death.
    let mut extension = for_her.clone();
    extension.leave_type_code = "iddah_unpaid".into();
    extension.start_date = plus(death, 130);
    extension.end_date = plus(death, 150);
    leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &extension)
        .await
        .unwrap();

    // Another company does not find the request at all.
    let other = stranger(&w).await;
    let error = leave::requests::get(&w.leave, &caller(&other), request.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

/// R7: the employee asks for exam leave at least 15 days before; HR may send it later, with a warning.
#[tokio::test]
async fn exam_leave_needs_notice_unless_hr_sends_it() {
    let w = world().await;
    let meta = RequestMeta::default();
    // Today is 2026-12-11.
    let soon = input(None, "exam", date(2026, 12, 20), date(2026, 12, 20));
    let error = leave::requests::submit(&w.leave, &caller(&w.staff), &meta, &soon)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("start_date".to_owned(), "NOTICE_TOO_SHORT".to_owned())]
    );
    let mut by_hr = soon.clone();
    by_hr.employee_id = Some(w.staff_employee);
    let late = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &by_hr)
        .await
        .unwrap();
    assert_eq!(late.warnings, [leave::requests::LATE_EXAM_REQUEST]);
    // Far enough from both the test clock and the database clock that stamps `created_at`.
    let in_time = input(None, "exam", date(2028, 1, 4), date(2028, 1, 4));
    let in_time = leave::requests::submit(&w.leave, &caller(&w.staff), &meta, &in_time)
        .await
        .unwrap();
    assert!(in_time.warnings.is_empty());
}

/// A company that used leave before T-0178 gets the new types and ONE new version of the four older types it has,
/// from today; its versions, requests and balances are not touched, and its deleted holidays do not come back.
#[tokio::test]
async fn a_company_that_used_leave_before_gets_the_new_types_once() {
    let w = world().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    // The 8 types as the release before seeded them (no T-0178 column set).
    for one in leave::law::default_types().into_iter().take(8) {
        let (annual, after, threshold) = one
            .accrual
            .map_or((None, None, None), |(a, b, c)| (Some(a), Some(b), Some(c)));
        let tiers =
            (!one.pay_tiers.is_empty()).then(|| serde_json::to_value(one.pay_tiers).unwrap());
        sqlx::query(
            "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count, \
             annual_days, annual_days_after, threshold_years, pay_tiers, pay_bp, min_days, max_days, \
             once_per_employment, min_service_days, gender) \
             VALUES ($1, $2, DATE '2005-01-01', $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
        )
        .bind(t)
        .bind(one.code)
        .bind(one.name_ar)
        .bind(one.name_en)
        .bind(one.balance_rule.db_value())
        .bind(one.day_count.db_value())
        .bind(annual)
        .bind(after)
        .bind(threshold)
        .bind(tiers)
        .bind(one.pay_bp)
        .bind(one.min_days)
        .bind(one.max_days)
        .bind(one.once_per_employment)
        .bind(one.min_service_days)
        .bind(one.gender)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    let old_request: Uuid = sqlx::query_scalar(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown) SELECT $1, $2, id, code, DATE '2026-03-01', DATE '2026-03-02', 2, \
         '[{\"days\": 2, \"pay_bp\": 10000}]' FROM leave_types WHERE tenant_id = $1 AND code = 'marriage' \
         RETURNING id",
    )
    .bind(t)
    .bind(w.staff_employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let before = reload_id(&w, old_request).await;

    for _ in 0..2 {
        let types = leave::types::list(&w.leave, &caller(&w.hr)).await.unwrap();
        assert_eq!(types.items.len(), 18);
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let versions: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT code, count(*), count(law_ref) FROM leave_types WHERE tenant_id = $1 GROUP BY code ORDER BY code",
    )
    .bind(t)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let holidays: i64 =
        sqlx::query_scalar("SELECT count(*) FROM leave_holidays WHERE tenant_id = $1")
            .bind(t)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    for (code, count, with_law_ref) in &versions {
        let upgraded = ["marriage", "bereavement", "paternity", "exam"].contains(&code.as_str());
        let older = ["annual", "sick", "hajj", "unpaid"].contains(&code.as_str());
        let expected = if upgraded {
            (2, 1)
        } else if older {
            (1, 0)
        } else {
            (1, 1)
        };
        assert_eq!((*count, *with_law_ref), expected, "{code}");
    }
    assert_eq!(versions.len(), 18);
    assert_eq!(
        holidays, 0,
        "a company that has leave types got its holidays before: none come back"
    );
    // The request made before is read as it was.
    assert_eq!(reload_id(&w, old_request).await, before);
    assert_eq!(before.event_date, None);
}

async fn reload_id(w: &World, id: Uuid) -> LeaveRequest {
    leave::requests::get(&w.leave, &caller(&w.owner), id)
        .await
        .unwrap()
}

/// A new version of `code` from `from`: the version in force today, the T-0178 / T-0248 fields left out (kept).
async fn version_input(
    w: &World,
    code: &str,
    from: CivilDate,
) -> leave::types::LeaveTypeVersionInput {
    let current = leave::types::list(&w.leave, &caller(&w.hr))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.code == code)
        .unwrap();
    leave::types::LeaveTypeVersionInput {
        half_day_allowed: None,
        request_max_past_days: None,
        request_max_future_days: None,
        effective_from: from,
        name_ar: current.name_ar,
        name_en: current.name_en,
        enabled: current.enabled,
        balance_rule: current.balance_rule,
        day_count: current.day_count,
        annual_days: current.annual_days,
        annual_days_after: current.annual_days_after,
        threshold_years: current.threshold_years,
        pay_tiers: current.pay_tiers,
        pay_bp: current.pay_bp,
        min_days: current.min_days,
        max_days: current.max_days,
        once_per_employment: current.once_per_employment,
        min_service_days: current.min_service_days,
        gender: current.gender,
        paper_after_days: current.paper_after_days,
        event_rule: None,
        event_window_days: None,
        self_service: None,
        private: None,
        min_notice_days: None,
        law_ref: None,
        max_days_per_year: None,
        audience: None,
    }
}

fn below_minimum(field: &str) -> Vec<(String, String)> {
    vec![(field.to_owned(), "BELOW_STATUTORY_MINIMUM".to_owned())]
}

/// T-0248 q592-2, q592-3 and the yearly limit, through the version endpoint: the event date the law counts from stays
/// REQUIRED, Iddah stays with HR, and only unpaid leave takes a yearly limit; `floor` says so.
#[tokio::test]
async fn the_floor_keeps_the_event_date_iddah_with_hr_and_yearly_limits_off_statutory_types() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = RequestMeta::default();
    let from = date(2027, 1, 1);
    for code in ["maternity", "iddah", "paternity"] {
        let mut input = version_input(&w, code, from).await;
        input.event_rule = Some(leave::law::EventRule::None);
        input.event_window_days = Some(None);
        let error = leave::types::create_version(&w.leave, &hr, &meta, code, &input)
            .await
            .unwrap_err();
        assert_eq!(field_codes(&error), below_minimum("event_rule"), "{code}");
    }
    let mut input = version_input(&w, "iddah", from).await;
    input.self_service = Some(true);
    let error = leave::types::create_version(&w.leave, &hr, &meta, "iddah", &input)
        .await
        .unwrap_err();
    assert_eq!(field_codes(&error), below_minimum("self_service"));
    let mut input = version_input(&w, "bereavement", from).await;
    input.max_days_per_year = Some(Some(10));
    let error = leave::types::create_version(&w.leave, &hr, &meta, "bereavement", &input)
        .await
        .unwrap_err();
    assert_eq!(field_codes(&error), below_minimum("max_days_per_year"));
    let mut input = version_input(&w, "unpaid", from).await;
    input.max_days_per_year = Some(Some(367));
    let error = leave::types::create_version(&w.leave, &hr, &meta, "unpaid", &input)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("max_days_per_year".to_owned(), "OUT_OF_RANGE".to_owned())]
    );
    input.max_days_per_year = Some(Some(20));
    let created = leave::types::create_version(&w.leave, &hr, &meta, "unpaid", &input)
        .await
        .unwrap();
    assert_eq!(created.max_days_per_year, Some(20));
    let types = leave::types::list(&w.leave, &hr).await.unwrap().items;
    let floor = |code: &str| {
        types
            .iter()
            .find(|one| one.code == code)
            .and_then(|one| one.floor.clone())
            .unwrap()
    };
    assert!(floor("unpaid").max_days_per_year_allowed);
    assert!(!floor("marriage").max_days_per_year_allowed);
    assert_eq!(
        floor("maternity").event_rule,
        leave::law::EventRule::Required
    );
    assert!(!floor("iddah_short").self_service);
    assert!(floor("maternity").self_service);
}

/// T-0248 S2 (R10): unpaid leave limited to 10 days a year. A request across 31 December counts 7 days in 2026 and 3 in
/// 2027; PENDING requests count; the refusal tells the days left in that year.
#[tokio::test]
async fn the_yearly_limit_counts_each_year_across_31_december() {
    let w = world().await;
    let hr = caller(&w.hr);
    let staff = caller(&w.staff);
    let meta = RequestMeta::default();
    let mut limited = version_input(&w, "unpaid", date(2026, 1, 1)).await;
    limited.max_days_per_year = Some(Some(10));
    leave::types::create_version(&w.leave, &hr, &meta, "unpaid", &limited)
        .await
        .unwrap();
    let ask = |start, end| input(None, "unpaid", start, end);
    let across = leave::requests::submit(
        &w.leave,
        &staff,
        &meta,
        &ask(date(2026, 12, 25), date(2027, 1, 3)),
    )
    .await
    .unwrap();
    assert_eq!(across.days, 10);
    let refused = |error: AppError, left: &str| {
        assert_eq!(
            field_codes(&error),
            [("end_date".to_owned(), "ABOVE_YEARLY_LIMIT".to_owned())]
        );
        assert!(error.message.contains(left), "{}", error.message);
    };
    let error = leave::requests::submit(
        &w.leave,
        &staff,
        &meta,
        &ask(date(2026, 12, 20), date(2026, 12, 23)),
    )
    .await
    .unwrap_err();
    refused(error, "3 days in 2026");
    leave::requests::submit(
        &w.leave,
        &staff,
        &meta,
        &ask(date(2026, 12, 20), date(2026, 12, 22)),
    )
    .await
    .unwrap();
    let error = leave::requests::submit(
        &w.leave,
        &staff,
        &meta,
        &ask(date(2027, 1, 10), date(2027, 1, 17)),
    )
    .await
    .unwrap_err();
    refused(error, "7 days in 2027");
    leave::requests::submit(
        &w.leave,
        &staff,
        &meta,
        &ask(date(2027, 1, 10), date(2027, 1, 16)),
    )
    .await
    .unwrap();
}

/// T-0248 q592-4: a company that made a LATER version of bereavement and exam before T-0178 (not in force yet) gets
/// the event rule of the law on that version too, so the rules do not drop out the day it starts. A version made after
/// the upgrade is left as HR saved it.
#[tokio::test]
async fn a_later_version_made_before_t0178_gets_the_event_rules() {
    let w = world().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (code, from) in [
        ("bereavement", "2005-01-01"),
        ("bereavement", "2030-01-01"),
        ("exam", "2005-01-01"),
        ("exam", "2030-01-01"),
    ] {
        let one = leave::law::statutory(code).unwrap();
        // As the release before T-0178 wrote a version (no T-0178 column set).
        sqlx::query(
            "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count, \
             pay_bp, max_days) VALUES ($1, $2, $3::date, $4, $5, 'NONE', $6, $7, $8)",
        )
        .bind(t)
        .bind(code)
        .bind(from)
        .bind(one.name_ar)
        .bind(one.name_en)
        .bind(one.day_count.db_value())
        .bind(one.pay_bp)
        .bind(one.max_days)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let hr = caller(&w.hr);
    for _ in 0..2 {
        leave::types::list(&w.leave, &hr).await.unwrap();
    }
    let world = &w;
    let later = |code: &'static str, from: &'static str| async move {
        let mut tx = world
            .db
            .app_user()
            .begin_tenant(&world.tenant)
            .await
            .unwrap();
        let row: (String, i32, Option<String>) = sqlx::query_as(
            "SELECT event_rule, min_notice_days, law_ref FROM leave_types \
             WHERE tenant_id = $1 AND code = $2 AND effective_from = $3::date",
        )
        .bind(t)
        .bind(code)
        .bind(from)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    };
    assert_eq!(
        later("bereavement", "2030-01-01").await,
        ("REQUIRED".to_owned(), 0, Some("Art. 113".to_owned()))
    );
    assert_eq!(
        later("exam", "2030-01-01").await,
        ("OPTIONAL".to_owned(), 15, Some("Art. 115".to_owned()))
    );
    // The version in force before the upgrade is history: never changed.
    assert_eq!(
        later("bereavement", "2005-01-01").await,
        ("NONE".to_owned(), 0, None)
    );
    // Made after the upgrade, without a law reference on purpose: kept as saved.
    let mut input = version_input(&w, "bereavement", date(2031, 1, 1)).await;
    input.law_ref = Some(None);
    leave::types::create_version(
        &w.leave,
        &hr,
        &RequestMeta::default(),
        "bereavement",
        &input,
    )
    .await
    .unwrap();
    leave::types::list(&w.leave, &hr).await.unwrap();
    assert_eq!(
        later("bereavement", "2031-01-01").await,
        ("REQUIRED".to_owned(), 0, None)
    );
}

/// A company type as T-0248 R10 makes it: one day off at full pay, 2 days per request at most.
fn company_type(
    code: &str,
    audience: Option<approvals::audience::Audience>,
) -> leave::types::LeaveTypeCreateInput {
    leave::types::LeaveTypeCreateInput {
        half_day_allowed: false,
        request_max_past_days: None,
        request_max_future_days: None,
        code: code.into(),
        name_ar: "يوم المنشأة".into(),
        name_en: "Company day off".into(),
        effective_from: date(2026, 1, 1),
        day_count: leave::law::DayCount::Calendar,
        pay_bp: leave::law::FULL_PAY_BP,
        max_days: Some(2),
        max_days_per_year: None,
        once_per_employment: false,
        min_service_days: 0,
        event_rule: leave::law::EventRule::None,
        paper_after_days: None,
        private: false,
        self_service: true,
        audience,
    }
}

/// T-0248 S2 part 2 (R10, R11): HR makes the company's own type; only its audience may ask for it (by org unit, by
/// group, self and on behalf alike) and sees it in `requestable_types`; a group an audience names is in use and is
/// not deleted; a stopped type's PENDING request is still decided; another company does not find the code.
#[tokio::test]
async fn company_types_are_made_by_hr_and_asked_for_only_by_their_audience() {
    use approvals::audience::Audience;
    let w = world().await;
    let meta = RequestMeta::default();
    let hr = caller(&w.hr);
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET org_unit_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(t)
        .bind(w.staff_employee)
        .bind(unit)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // The code and the pay of a company type.
    let error = leave::types::create_type(&w.leave, &hr, &meta, &company_type("day_off", None))
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("code".to_owned(), "INVALID_VALUE".to_owned())]
    );
    let mut half = company_type("co_half", None);
    half.pay_bp = 5_000;
    let error = leave::types::create_type(&w.leave, &hr, &meta, &half)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("pay_bp".to_owned(), "INVALID_VALUE".to_owned())]
    );
    let error = leave::types::create_type(
        &w.leave,
        &caller(&w.staff),
        &meta,
        &company_type("co_mine", None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // By org unit: the warehouse only.
    let warehouse = Audience {
        org_unit_ids: vec![unit],
        ..Audience::default()
    };
    let created = leave::types::create_type(
        &w.leave,
        &hr,
        &meta,
        &company_type("co_unit_day", Some(warehouse.clone())),
    )
    .await
    .unwrap();
    assert_eq!(
        (
            created.origin,
            created.balance_rule,
            created.floor.is_none()
        ),
        (
            leave::law::LeaveOrigin::Company,
            leave::law::BalanceRule::None,
            true
        )
    );
    assert_eq!(created.audience, Some(warehouse.clone()));
    // Hardening s631-2: the type list shows the audience (its units, roles, groups and named employees) only to a
    // holder of `leave.type.manage` over the whole company; the others read null and the hidden flag.
    let listed_for = |who: Principal| {
        let leave = w.leave.clone();
        async move {
            leave::types::list(&leave, &caller(&who))
                .await
                .unwrap()
                .items
                .into_iter()
                .find(|one| one.code == "co_unit_day")
                .unwrap()
        }
    };
    let for_hr = listed_for(w.hr).await;
    assert_eq!(
        (for_hr.audience, for_hr.audience_hidden),
        (Some(warehouse.clone()), false)
    );
    for who in [w.staff, w.manager] {
        let seen = listed_for(who).await;
        assert_eq!((seen.audience, seen.audience_hidden), (None, true));
    }
    let statutory = listed_for_code(&w, w.staff, "annual").await;
    assert_eq!(
        (statutory.audience, statutory.audience_hidden),
        (None, false)
    );
    let error = leave::types::create_type(&w.leave, &hr, &meta, &company_type("co_unit_day", None))
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, field_codes(&error)),
        (
            ErrorCode::Conflict,
            vec![("code".to_owned(), "DUPLICATE".to_owned())]
        )
    );
    let requestable = |who: &Principal| {
        let who = *who;
        let leave = w.leave.clone();
        async move {
            leave::requests::me(&leave, &caller(&who))
                .await
                .unwrap()
                .requestable_types
                .into_iter()
                .map(|one| one.code)
                .collect::<Vec<_>>()
        }
    };
    assert!(
        requestable(&w.staff)
            .await
            .contains(&"co_unit_day".to_owned())
    );
    assert!(
        !requestable(&w.manager)
            .await
            .contains(&"co_unit_day".to_owned())
    );
    let day = |code: &str, employee: Option<Uuid>, d: u32| {
        input(employee, code, date(2026, 12, d), date(2026, 12, d))
    };
    let pending = leave::requests::submit(
        &w.leave,
        &caller(&w.staff),
        &meta,
        &day("co_unit_day", None, 20),
    )
    .await
    .unwrap();
    let not_eligible = vec![("leave_type_code".to_owned(), "NOT_ELIGIBLE".to_owned())];
    let error = leave::requests::submit(
        &w.leave,
        &caller(&w.manager),
        &meta,
        &day("co_unit_day", None, 20),
    )
    .await
    .unwrap_err();
    assert_eq!(field_codes(&error), not_eligible);
    let error = leave::requests::submit(
        &w.leave,
        &hr,
        &meta,
        &day("co_unit_day", Some(w.manager_employee), 20),
    )
    .await
    .unwrap_err();
    assert_eq!(field_codes(&error), not_eligible, "on behalf alike");

    // By group: a list holding the new hire only.
    let owner = caller(&w.owner);
    let people_ctx = people::Ctx {
        database: &w.leave.database,
        keyring: None,
        caller: &owner,
    };
    let group = people::groups::create(
        &people_ctx,
        &meta,
        &people::groups::GroupInput {
            name_ar: "قائمة".into(),
            name_en: "List".into(),
            description: None,
            kind: people::groups::GroupKind::Static,
            rules: people::groups::rules::GroupRules::default(),
            people: vec![people::groups::NamedPersonInput {
                employee_id: w.newbie_employee,
                mode: people::groups::rules::NamedMode::Include,
            }],
            manager_employee_id: None,
            extra_manager_ids: Vec::new(),
        },
    )
    .await
    .unwrap();
    let unknown = Audience {
        group_ids: vec![Uuid::now_v7()],
        ..Audience::default()
    };
    let error = leave::types::create_type(
        &w.leave,
        &hr,
        &meta,
        &company_type("co_group_day", Some(unknown)),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("audience.group_ids[0]".to_owned(), "NOT_FOUND".to_owned())]
    );
    let listed = Audience {
        group_ids: vec![group.id],
        ..Audience::default()
    };
    leave::types::create_type(
        &w.leave,
        &hr,
        &meta,
        &company_type("co_group_day", Some(listed.clone())),
    )
    .await
    .unwrap();
    leave::requests::submit(
        &w.leave,
        &hr,
        &meta,
        &day("co_group_day", Some(w.newbie_employee), 22),
    )
    .await
    .unwrap();
    let error = leave::requests::submit(
        &w.leave,
        &hr,
        &meta,
        &day("co_group_day", Some(w.staff_employee), 22),
    )
    .await
    .unwrap_err();
    assert_eq!(field_codes(&error), not_eligible);
    // The group is in use: listed, and not deleted.
    people::groups::uses::register(Arc::new(leave::audience::LeaveTypeGroupUses));
    let uses = people::groups::list_uses(&people_ctx, group.id)
        .await
        .unwrap()
        .items;
    assert!(
        uses.iter().any(
            |one| one.kind == people::groups::uses::GroupUseKind::LeaveTypeAudience
                && one.code.as_deref() == Some("co_group_day")
        ),
        "{uses:?}"
    );
    let error = people::groups::delete(&people_ctx, &meta, group.id, group.version)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);

    // A statutory type takes no audience.
    let mut statutory = version_input(&w, "marriage", date(2027, 1, 1)).await;
    statutory.audience = Some(Some(listed));
    let error = leave::types::create_version(&w.leave, &hr, &meta, "marriage", &statutory)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("audience".to_owned(), "NOT_ALLOWED".to_owned())]
    );

    // Stopped from the 21st (a new version, never a delete): the PENDING request of the 20th is still decided.
    let mut stop = version_input(&w, "co_unit_day", date(2026, 12, 21)).await;
    stop.enabled = false;
    let stopped = leave::types::create_version(&w.leave, &hr, &meta, "co_unit_day", &stop)
        .await
        .unwrap();
    assert!(!stopped.enabled);
    decide(&w, &w.manager, &pending, Decision::Approve).await;
    decide(&w, &w.hr, &pending, Decision::Approve).await;
    drain(&w).await;
    assert_eq!(reload(&w, &pending).await.status, LeaveStatus::Approved);

    // Another company does not find the code.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let error =
        leave::types::create_version(&w.leave, &caller(&other_hr), &meta, "co_unit_day", &stop)
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

async fn listed_for_code(w: &World, who: Principal, code: &str) -> leave::types::LeaveType {
    leave::types::list(&w.leave, &caller(&who))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.code == code)
        .unwrap()
}

/// Hardening s631-4 / d0077-3: two creates of one company code at once (different start dates, so the row key alone
/// would let both in) end with one type and one DUPLICATE.
#[tokio::test]
async fn two_parallel_creates_of_one_code_make_one_type() {
    let w = world().await;
    let meta = RequestMeta::default();
    let hr = caller(&w.hr);
    let first = company_type("co_race", None);
    let mut second = company_type("co_race", None);
    second.effective_from = date(2026, 2, 1);
    let (a, b) = tokio::join!(
        leave::types::create_type(&w.leave, &hr, &meta, &first),
        leave::types::create_type(&w.leave, &hr, &meta, &second),
    );
    let failed: Vec<AppError> = [a, b].into_iter().filter_map(Result::err).collect();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(
        (failed[0].code, field_codes(&failed[0])),
        (
            ErrorCode::Conflict,
            vec![("code".to_owned(), "DUPLICATE".to_owned())]
        )
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM leave_types WHERE tenant_id = $1 AND code = 'co_race'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rows, 1);
    w.db.drop_database().await;
}

/// Every right of the role, except the personal-data ones (an HR clerk who sends leave on behalf of others but may not
/// read personal data).
struct NoPersonal;

impl access::AccessControl for NoPersonal {
    fn grants<'a>(
        &'a self,
        tx: &'a mut db::TenantTx,
        principal: &'a Principal,
        permission: access::Permission,
    ) -> access::GrantsFuture<'a> {
        if permission == people::PERSONAL_READ || permission == people::PERSONAL_WRITE {
            return Box::pin(async { Ok(access::Grants::none()) });
        }
        ACCESS.grants(tx, principal, permission)
    }
}
static NO_PERSONAL: NoPersonal = NoPersonal;

/// Hardening s631-1: on someone's behalf, NOT_ELIGIBLE would tell whether she is in a group built on a personal field.
/// A sender without the personal-data right gets one 403 for a member and a non-member alike; a sender with it gets
/// the verdict.
#[tokio::test]
async fn on_behalf_eligibility_tells_no_personal_group_membership() {
    use approvals::audience::Audience;
    use people::custom_fields::{
        self, CustomFieldCategory, CustomFieldInput, CustomFieldOptionInput, CustomFieldType,
        CustomFieldValue, CustomFieldValueInput, CustomFieldValuesInput,
    };
    use people::groups::rules::{GroupCondition, GroupConditionField, GroupRuleSet, GroupRules};
    let w = world().await;
    let meta = RequestMeta::default();
    let hr = caller(&w.hr);
    let ctx = people::Ctx {
        database: &w.leave.database,
        keyring: None,
        caller: &hr,
    };
    // A PERSONAL choice field; the new hire holds "North".
    let region = custom_fields::create(
        &ctx,
        &meta,
        &CustomFieldInput {
            field_type: CustomFieldType::MultiChoice,
            category: CustomFieldCategory::Personal,
            label_ar: "المنطقة".into(),
            label_en: "Home region".into(),
            required: false,
            position: None,
            options: vec![
                CustomFieldOptionInput {
                    id: None,
                    label_ar: "الشمال".into(),
                    label_en: "North".into(),
                },
                CustomFieldOptionInput {
                    id: None,
                    label_ar: "الجنوب".into(),
                    label_en: "South".into(),
                },
            ],
        },
    )
    .await
    .unwrap();
    let north = region
        .options
        .iter()
        .find(|option| option.label_en == "North")
        .unwrap()
        .id
        .clone();
    custom_fields::update_values(
        &ctx,
        &meta,
        w.newbie_employee,
        &CustomFieldValuesInput {
            values: vec![CustomFieldValueInput {
                field_id: region.id,
                value: Some(CustomFieldValue {
                    option_ids: Some(vec![north.clone()]),
                    ..CustomFieldValue::default()
                }),
                expected_version: None,
            }],
        },
    )
    .await
    .unwrap();
    let group = people::groups::create(
        &ctx,
        &meta,
        &people::groups::GroupInput {
            name_ar: "الشمال".into(),
            name_en: "North".into(),
            description: None,
            kind: people::groups::GroupKind::Dynamic,
            rules: GroupRules {
                include: vec![GroupRuleSet {
                    conditions: vec![GroupCondition {
                        field: GroupConditionField::CustomField,
                        ids: Vec::new(),
                        values: vec![north],
                        min: None,
                        max: None,
                        in_probation: None,
                        field_id: Some(region.id),
                    }],
                }],
                exclude: Vec::new(),
            },
            people: Vec::new(),
            manager_employee_id: None,
            extra_manager_ids: Vec::new(),
        },
    )
    .await
    .unwrap();
    leave::types::create_type(
        &w.leave,
        &hr,
        &meta,
        &company_type(
            "co_north_day",
            Some(Audience {
                group_ids: vec![group.id],
                ..Audience::default()
            }),
        ),
    )
    .await
    .unwrap();

    let clerk = Caller {
        principal: w.hr,
        access: &NO_PERSONAL,
    };
    let day = |employee: Uuid| {
        input(
            Some(employee),
            "co_north_day",
            date(2026, 12, 22),
            date(2026, 12, 22),
        )
    };
    for employee in [w.newbie_employee, w.staff_employee] {
        let error = leave::requests::submit(&w.leave, &clerk, &meta, &day(employee))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden, "{error:?}");
    }
    // With the personal-data right the verdict is given.
    let error = leave::requests::submit(&w.leave, &hr, &meta, &day(w.staff_employee))
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("leave_type_code".to_owned(), "NOT_ELIGIBLE".to_owned())]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_annual_balance_is_checked_on_the_last_day_accrued_or_for_the_full_year() {
    let w = world().await;
    let submit = |start: CivilDate, end: CivilDate| {
        let leave = w.leave.clone();
        let hr = w.hr;
        let newbie = w.newbie_employee;
        async move {
            leave::requests::submit(
                &leave,
                &caller(&hr),
                &RequestMeta::default(),
                &input(Some(newbie), "annual", start, end),
            )
            .await
        }
    };
    let insufficient = || {
        vec![(
            "leave_type_code".to_owned(),
            "INSUFFICIENT_BALANCE".to_owned(),
        )]
    };
    // The new hire (2026-11-01) earns 21 days a year. Accrued (the default): 5 working days from 2027-01-03 need more
    // than the 3.85 days earned by the last day.
    let error = submit(date(2027, 1, 3), date(2027, 1, 7))
        .await
        .unwrap_err();
    assert_eq!(field_codes(&error), insufficient());
    // Checked on the last day, not the start: 4.83 days are earned by 2027-01-24, 5.06 by 2027-01-28.
    let hire = date(2026, 11, 1).as_naive();
    assert!(leave::law::accrued_x100(hire, date(2027, 1, 24).as_naive(), 21, 30, 5) < 500);
    assert!(leave::law::accrued_x100(hire, date(2027, 1, 28).as_naive(), 21, 30, 5) >= 500);
    submit(date(2027, 1, 24), date(2027, 1, 28)).await.unwrap();

    // Full year: the 21 days of the service year ending 2027-10-31 are there from the first day.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'leave.annual_availability', 'string', $2)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(json!("FULL_YEAR"))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    submit(date(2027, 1, 3), date(2027, 1, 7)).await.unwrap();
    // 21 − 10 pending = 11 days left: three weeks are still too much.
    let error = submit(date(2027, 2, 7), date(2027, 2, 25))
        .await
        .unwrap_err();
    assert_eq!(field_codes(&error), insufficient());
    w.db.drop_database().await;
}

// --- T-0254 S1: the request date window ---------------------------------------------------------------

/// The default roles without `leave.request.outside_window`: an HR administrator who may send on behalf of anyone,
/// but not outside the window.
struct WithoutWindowRight;

impl access::AccessControl for WithoutWindowRight {
    fn grants<'a>(
        &'a self,
        tx: &'a mut db::TenantTx,
        principal: &'a Principal,
        permission: access::Permission,
    ) -> access::GrantsFuture<'a> {
        if permission == leave::REQUEST_OUTSIDE_WINDOW {
            return Box::pin(async { Ok(access::Grants::none()) });
        }
        access::AccessControl::grants(&ACCESS, tx, principal, permission)
    }
}

async fn set_window(w: &World, past: i64, future: i64) {
    tenancy::settings::update_settings(
        w.db.app_user(),
        &caller(&w.owner),
        &RequestMeta::default(),
        &[
            tenancy::settings::SettingChange {
                key: "leave.request_max_past_days".into(),
                value: Some(json!(past)),
            },
            tenancy::settings::SettingChange {
                key: "leave.request_max_future_days".into(),
                value: Some(json!(future)),
            },
        ],
    )
    .await
    .unwrap();
}

async fn requestable(
    w: &World,
    who: &Principal,
    code: &str,
) -> leave::requests::RequestableLeaveType {
    leave::requests::me(&w.leave, &caller(who))
        .await
        .unwrap()
        .requestable_types
        .into_iter()
        .find(|one| one.code == code)
        .unwrap()
}

/// T-0254 S1: no window by default; with the company window an employee's start outside it is refused with the range
/// in the message, on both sides; inside it passes; `GET /v1/leave/me` names the range per type.
#[tokio::test]
async fn the_company_window_holds_for_the_employee_and_is_shown_per_type() {
    let w = world().await;
    let meta = RequestMeta::default();
    let staff = caller(&w.staff);
    // Default: no limit, nothing shown.
    let annual = requestable(&w, &w.staff, "annual").await;
    assert_eq!(
        (annual.earliest_start_date, annual.latest_start_date),
        (None, None)
    );

    // Today is 2026-12-11: from 2026-12-06 to 2027-02-09.
    set_window(&w, 5, 60).await;
    let annual = requestable(&w, &w.staff, "annual").await;
    assert_eq!(
        (annual.earliest_start_date, annual.latest_start_date),
        (Some(date(2026, 12, 6)), Some(date(2027, 2, 9)))
    );
    let early = input(None, "annual", date(2026, 12, 3), date(2026, 12, 3));
    let error = leave::requests::submit(&w.leave, &staff, &meta, &early)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(
        field_codes(&error),
        [coded("start_date", "BEFORE_REQUEST_WINDOW")]
    );
    assert_eq!(
        error.message,
        "The start date must be from 2026-12-06 to 2027-02-09."
    );
    let late = input(None, "annual", date(2027, 2, 10), date(2027, 2, 10));
    let error = leave::requests::submit(&w.leave, &staff, &meta, &late)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [coded("start_date", "AFTER_REQUEST_WINDOW")]
    );
    // A reason changes nothing for one without the right.
    let mut with_reason = early.clone();
    with_reason.outside_window_reason = Some("synthetic reason".into());
    let error = leave::requests::submit(&w.leave, &staff, &meta, &with_reason)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [coded("start_date", "BEFORE_REQUEST_WINDOW")]
    );
    // Both ends are inside.
    for day in [date(2026, 12, 6), date(2027, 2, 9)] {
        let edge = input(None, "annual", day, day);
        leave::requests::submit(&w.leave, &staff, &meta, &edge)
            .await
            .unwrap();
    }
    // 0 days in the past: today is the first day.
    set_window(&w, 0, -1).await;
    let annual = requestable(&w, &w.staff, "annual").await;
    assert_eq!(
        (annual.earliest_start_date, annual.latest_start_date),
        (Some(date(2026, 12, 11)), None)
    );
    let yesterday = input(None, "annual", date(2026, 12, 10), date(2026, 12, 10));
    let error = leave::requests::submit(&w.leave, &staff, &meta, &yesterday)
        .await
        .unwrap_err();
    assert_eq!(
        error.message,
        "The start date must be from 2026-12-11 to any later day."
    );
    w.db.drop_database().await;
}

/// T-0254 S1: HR on behalf passes the window only with `leave.request.outside_window` on the employee AND a reason,
/// and the reason is in the audit entry; an on-behalf sender without the right is held like the employee; another
/// company never reaches the employee.
#[tokio::test]
async fn hr_passes_the_window_only_with_the_right_and_a_reason_audited() {
    let w = world().await;
    let meta = RequestMeta::default();
    set_window(&w, 5, 60).await;
    let early = input(
        Some(w.staff_employee),
        "annual",
        date(2026, 11, 30),
        date(2026, 11, 30),
    );
    let error = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &early)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [coded("outside_window_reason", "REQUIRED")]
    );
    let mut blank = early.clone();
    blank.outside_window_reason = Some("   ".into());
    let error = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &blank)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [coded("outside_window_reason", "REQUIRED")]
    );
    let mut long = early.clone();
    long.outside_window_reason = Some("x".repeat(501));
    let error = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &long)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [coded("outside_window_reason", "TOO_LONG")]
    );

    // Without the right: the same refusal as the employee's, reason or not.
    let without = WithoutWindowRight;
    let held = Caller {
        principal: w.hr,
        access: &without,
    };
    let mut reasoned = early.clone();
    reasoned.outside_window_reason = Some("  Synthetic: the paper came late.  ".into());
    let error = leave::requests::submit(&w.leave, &held, &meta, &reasoned)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [coded("start_date", "BEFORE_REQUEST_WINDOW")]
    );

    // Another company's owner holds every right, but not on this employee.
    let other = stranger(&w).await;
    let error = leave::requests::submit(&w.leave, &caller(&other), &meta, &reasoned)
        .await
        .unwrap_err();
    assert!(
        matches!(error.code, ErrorCode::NotFound | ErrorCode::Forbidden),
        "{error:?}"
    );

    // With the right and the reason: sent, the reason (trimmed) in the audit entry only.
    let sent = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &reasoned)
        .await
        .unwrap();
    assert_eq!(sent.start_date, date(2026, 11, 30));
    assert_eq!(sent.status, LeaveStatus::Pending);
    let admin = w.db.admin_pool().await;
    let audited: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'leave.request.submit' \
         AND entity_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(sent.id)
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(audited.len(), 1);
    assert_eq!(
        audited[0]["outside_window_reason"],
        json!("Synthetic: the paper came late.")
    );
    // Inside the window nothing is asked and nothing is written.
    let inside = input(
        Some(w.staff_employee),
        "annual",
        date(2026, 12, 7),
        date(2026, 12, 7),
    );
    let sent = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &inside)
        .await
        .unwrap();
    let audited: serde_json::Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'leave.request.submit' \
         AND entity_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(sent.id)
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(audited["outside_window_reason"], serde_json::Value::Null);
    drop(admin);
    w.db.drop_database().await;
}

/// T-0254 S1: a type's own window replaces the company's (-1 = no limit for the type, 0 = today), is kept by a later
/// version that leaves it out, is checked for its range, and shows on the type and in `GET /v1/leave/me`.
#[tokio::test]
async fn a_type_window_replaces_the_company_window() {
    let w = world().await;
    let meta = RequestMeta::default();
    let hr = caller(&w.hr);
    set_window(&w, 5, 60).await;
    let mut own = company_type("co_window", None);
    own.request_max_past_days = Some(-1);
    own.request_max_future_days = Some(0);
    let made = leave::types::create_type(&w.leave, &hr, &meta, &own)
        .await
        .unwrap();
    assert_eq!(
        (made.request_max_past_days, made.request_max_future_days),
        (Some(-1), Some(0))
    );
    let shown = requestable(&w, &w.staff, "co_window").await;
    assert_eq!(
        (shown.earliest_start_date, shown.latest_start_date),
        (None, Some(date(2026, 12, 11)))
    );
    let staff = caller(&w.staff);
    // Far in the past: no limit for this type, although the company says 5 days.
    let long_ago = input(None, "co_window", date(2026, 10, 5), date(2026, 10, 5));
    leave::requests::submit(&w.leave, &staff, &meta, &long_ago)
        .await
        .unwrap();
    let tomorrow = input(None, "co_window", date(2026, 12, 12), date(2026, 12, 12));
    let error = leave::requests::submit(&w.leave, &staff, &meta, &tomorrow)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [coded("start_date", "AFTER_REQUEST_WINDOW")]
    );

    // A statutory type takes its own window in a version; a later version that leaves it out keeps it.
    let mut version = version_input(&w, "annual", date(2026, 12, 2)).await;
    version.request_max_future_days = Some(Some(-1));
    let annual = leave::types::create_version(&w.leave, &hr, &meta, "annual", &version)
        .await
        .unwrap();
    assert_eq!(
        (annual.request_max_past_days, annual.request_max_future_days),
        (None, Some(-1))
    );
    let next_year = input(None, "annual", date(2027, 6, 1), date(2027, 6, 1));
    leave::requests::submit(&w.leave, &staff, &meta, &next_year)
        .await
        .unwrap();
    let later = version_input(&w, "annual", date(2026, 12, 3)).await;
    let kept = leave::types::create_version(&w.leave, &hr, &meta, "annual", &later)
        .await
        .unwrap();
    assert_eq!(kept.request_max_future_days, Some(-1));
    // Back to the company's value with null.
    let mut back = version_input(&w, "annual", date(2026, 12, 4)).await;
    back.request_max_future_days = Some(None);
    let back = leave::types::create_version(&w.leave, &hr, &meta, "annual", &back)
        .await
        .unwrap();
    assert_eq!(back.request_max_future_days, None);
    let shown = requestable(&w, &w.staff, "annual").await;
    assert_eq!(shown.latest_start_date, Some(date(2027, 2, 9)));

    // Out of range.
    for (past, future, field) in [
        (Some(-2), None, "request_max_past_days"),
        (None, Some(3651), "request_max_future_days"),
    ] {
        let mut bad = version_input(&w, "annual", date(2027, 1, 1)).await;
        bad.request_max_past_days = Some(past);
        bad.request_max_future_days = Some(future);
        let error = leave::types::create_version(&w.leave, &hr, &meta, "annual", &bad)
            .await
            .unwrap_err();
        assert_eq!(field_codes(&error), [coded(field, "OUT_OF_RANGE")]);
    }
    w.db.drop_database().await;
}
