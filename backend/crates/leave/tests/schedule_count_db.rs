//! T-0254 S2 against a real PostgreSQL (TestDb): a type counted in working days counts the employee's own published
//! schedule (attendance roster), a date without one follows the company weekend, and the counted dates are stored on
//! the request so a roster change after the submit never moves it. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{CivilDate, FakeClock, TenantContext};
use leave::Leave;
use leave::requests::{LeaveRequest, LeaveRequestInput, LeaveStatus};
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

/// ISO weekdays: Sunday to Thursday, and Saturday to Thursday (six days).
const SUN_THU: [i16; 5] = [7, 1, 2, 3, 4];
const SAT_THU: [i16; 6] = [6, 7, 1, 2, 3, 4];

struct World {
    db: TestDb,
    tenant: TenantContext,
    leave: Leave,
    owner: Principal,
    hr: Principal,
    manager: Principal,
    staff: Principal,
    entity: Uuid,
    manager_employee: Uuid,
    /// Linked to `staff`, reports to the manager.
    staff_employee: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn date(m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(2026, m, d).unwrap()
}

fn dates(list: &[(u32, u32)]) -> Option<Vec<CivilDate>> {
    Some(list.iter().map(|(m, d)| date(*m, *d)).collect())
}

fn annual(employee: Option<Uuid>, start: CivilDate, end: CivilDate) -> LeaveRequestInput {
    LeaveRequestInput {
        day_part: None,
        outside_window_reason: None,
        employee_id: employee,
        leave_type_code: "annual".into(),
        start_date: start,
        end_date: end,
        note: None,
        paper_file_ids: Vec::new(),
        event_date: None,
    }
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
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 (a Friday) 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let leave = Leave::new(db.app_user().clone(), clock)
        .with_settlements(Arc::new(leave::demo::NoSettlements));
    let mut w = World {
        db,
        tenant,
        leave,
        owner,
        hr,
        manager,
        staff,
        entity,
        manager_employee: Uuid::nil(),
        staff_employee: Uuid::nil(),
    };
    w.manager_employee = employee(&w, "MGR", None).await;
    w.staff_employee = employee(&w, "STAFF", Some(w.manager_employee)).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (id, membership) in [
        (w.manager_employee, w.manager.membership_id),
        (w.staff_employee, w.staff.membership_id),
    ] {
        people::directory::seed_user_link(&mut tx, id, membership)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    w
}

/// A synthetic employee hired 2019-01-01 (enough annual balance).
async fn employee(w: &World, code: &str, manager: Option<Uuid>) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2019-01-01', $3) \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .bind(manager)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// A work pattern with these work days.
async fn pattern(w: &World, code: &str, work_days: &[i16]) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, grace_minutes, work_days) \
         VALUES ($1, $2, 'نمط', $2, TIME '08:00', TIME '16:00', 0, $3) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(work_days)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// A published roster row: STANDING from `from`, or TEMPORARY `from..=to`.
async fn assign(w: &World, shift: Uuid, employee: Uuid, from: CivilDate, to: Option<CivilDate>) {
    let kind = if to.is_some() {
        "TEMPORARY"
    } else {
        "STANDING"
    };
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from, effective_to, kind) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(shift)
    .bind(employee)
    .bind(from.as_naive())
    .bind(to.map(|day| day.as_naive()))
    .bind(kind)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn submit(w: &World, who: &Principal, input: &LeaveRequestInput) -> LeaveRequest {
    leave::requests::submit(&w.leave, &caller(who), &RequestMeta::default(), input)
        .await
        .unwrap()
}

async fn reload(w: &World, request: &LeaveRequest) -> LeaveRequest {
    leave::requests::get(&w.leave, &caller(&w.owner), request.id)
        .await
        .unwrap()
}

async fn preview(w: &World, employee: Uuid, start: CivilDate, end: CivilDate) -> i64 {
    leave::requests::day_count_for(
        &w.leave,
        &caller(&w.hr),
        "annual",
        start,
        end,
        None,
        Some(employee),
    )
    .await
    .unwrap()
    .days
}

async fn decide(w: &World, who: &Principal, request: &LeaveRequest) {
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
            decision: Decision::Approve,
            activation: detail.request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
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
        WorkerConfig::new("leave-schedule-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

#[tokio::test]
async fn a_sunday_to_thursday_roster_and_a_six_day_roster_count_the_same_dates_differently() {
    let w = world().await;
    let sun_thu = pattern(&w, "SUN_THU", &SUN_THU).await;
    let six_days = pattern(&w, "SAT_THU", &SAT_THU).await;
    let five = employee(&w, "FIVE", Some(w.manager_employee)).await;
    let six = employee(&w, "SIX", Some(w.manager_employee)).await;
    assign(&w, sun_thu, five, date(1, 1), None).await;
    assign(&w, six_days, six, date(1, 1), None).await;

    // Saturday 19 to Friday 25 December 2026 (no holiday in it).
    let (start, end) = (date(12, 19), date(12, 25));
    assert_eq!(preview(&w, five, start, end).await, 5);
    assert_eq!(preview(&w, six, start, end).await, 6);

    let five_request = submit(&w, &w.hr, &annual(Some(five), start, end)).await;
    let six_request = submit(&w, &w.hr, &annual(Some(six), start, end)).await;
    assert_eq!(five_request.days, 5);
    assert_eq!(
        five_request.counted_dates,
        dates(&[(12, 20), (12, 21), (12, 22), (12, 23), (12, 24)])
    );
    assert_eq!(six_request.days, 6);
    assert_eq!(
        six_request.counted_dates,
        dates(&[(12, 19), (12, 20), (12, 21), (12, 22), (12, 23), (12, 24)])
    );
    // The snapshot is what a reader gets back.
    assert_eq!(
        reload(&w, &six_request).await.counted_dates,
        six_request.counted_dates
    );
}

#[tokio::test]
async fn a_date_without_a_roster_follows_the_company_weekend() {
    let w = world().await;
    let six_days = pattern(&w, "SAT_THU", &SAT_THU).await;
    let nobody = employee(&w, "NOROSTER", Some(w.manager_employee)).await;
    let partly = employee(&w, "PARTLY", Some(w.manager_employee)).await;
    // Only 19–21 December are on the six-day roster; nothing covers the dates after.
    assign(&w, six_days, partly, date(12, 19), Some(date(12, 21))).await;

    // Saturday 19 to Saturday 26 December; the default company weekend is Friday + Saturday.
    let (start, end) = (date(12, 19), date(12, 26));
    let plain = submit(&w, &w.hr, &annual(Some(nobody), start, end)).await;
    assert_eq!(plain.days, 5);
    assert_eq!(
        plain.counted_dates,
        dates(&[(12, 20), (12, 21), (12, 22), (12, 23), (12, 24)])
    );
    // Saturday 19 counts (his roster), Saturday 26 does not (weekend rule): 6, neither 5 nor 7.
    let mixed = submit(&w, &w.hr, &annual(Some(partly), start, end)).await;
    assert_eq!(mixed.days, 6);
    assert_eq!(
        mixed.counted_dates,
        dates(&[(12, 19), (12, 20), (12, 21), (12, 22), (12, 23), (12, 24)])
    );
}

#[tokio::test]
async fn a_roster_change_after_approval_keeps_the_stored_count() {
    let w = world().await;
    let six_days = pattern(&w, "SAT_THU", &SAT_THU).await;
    let sun_thu = pattern(&w, "SUN_THU", &SUN_THU).await;
    assign(&w, six_days, w.staff_employee, date(1, 1), None).await;

    let (start, end) = (date(12, 19), date(12, 25));
    let request = submit(&w, &w.staff, &annual(None, start, end)).await;
    assert_eq!(request.days, 6);
    decide(&w, &w.manager, &request).await;
    decide(&w, &w.hr, &request).await;
    drain(&w).await;
    let approved = reload(&w, &request).await;
    assert_eq!(approved.status, LeaveStatus::Approved);

    // The roster moves him to Sunday–Thursday over those dates after the approval.
    assign(
        &w,
        sun_thu,
        w.staff_employee,
        date(12, 19),
        Some(date(12, 25)),
    )
    .await;
    // A new count sees the change...
    assert_eq!(preview(&w, w.staff_employee, start, end).await, 5);
    // ...the approved request does not.
    let after = reload(&w, &request).await;
    assert_eq!(after.days, 6);
    assert_eq!(after.counted_dates, approved.counted_dates);
    assert_eq!(
        after.counted_dates,
        dates(&[(12, 19), (12, 20), (12, 21), (12, 22), (12, 23), (12, 24)])
    );
}

#[tokio::test]
async fn the_database_refuses_counted_dates_that_disagree_with_the_request() {
    let w = world().await;
    let day = |d: u32| Some(date(12, d).as_naive());
    // Two dates for one day, a date outside the span, a NULL element: every one is refused.
    for counted in [vec![day(27), day(28)], vec![day(30)], vec![None]] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        leave::ensure_setup(&mut tx).await.unwrap();
        let error = sqlx::query(
            "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
             end_date, days, pay_breakdown, counted_dates) \
             SELECT tenant_id, $2, id, code, DATE '2026-12-27', DATE '2026-12-28', 1, '[]', $3 \
             FROM leave_types WHERE tenant_id = $1 AND code = 'annual' LIMIT 1",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.staff_employee)
        .bind(counted)
        .execute(&mut *tx)
        .await
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("leave_requests_counted_dates_check"),
            "{error}"
        );
    }
}
