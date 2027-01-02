//! T-0253 S1 against a real PostgreSQL (TestDb): half-day leave. The company switch and the type switch, the half's
//! clock times from the employee's shift, half a day off the balance, two halves of one day, the overlap rules, the
//! yearly limit in halves, the refusals with their reasons, and the table's own guards. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, TenantContext};
use leave::Leave;
use leave::balances::LeaveBalance;
use leave::cancel::{CancelLeaveInput, LeaveDays, PayRuns, PayRunsFuture};
use leave::half_day::{DayPart, HalfDay};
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

/// ISO weekdays: Sunday to Thursday.
const SUN_THU: [i16; 5] = [7, 1, 2, 3, 4];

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
    let leave = Leave::new(db.app_user().clone(), clock);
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
        WorkerConfig::new("leave-half-day-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// Monday 21 December 2026: a work day of the Sunday-to-Thursday pattern, ten days after "today".
fn monday() -> CivilDate {
    date(12, 21)
}

fn half(employee: Option<Uuid>, day: CivilDate, part: DayPart) -> LeaveRequestInput {
    LeaveRequestInput {
        day_part: Some(part),
        ..annual(employee, day, day)
    }
}

fn field_codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

fn coded(field: &str, code: &str) -> Vec<(String, String)> {
    vec![(field.to_owned(), code.to_owned())]
}

fn shown(part: DayPart, from: &str, to: &str) -> Option<HalfDay> {
    Some(HalfDay {
        day_part: part,
        start_time: from.into(),
        end_time: to.into(),
        starts_next_day: false,
        ends_next_day: false,
    })
}

async fn refused(w: &World, who: &Principal, input: &LeaveRequestInput) -> AppError {
    leave::requests::submit(&w.leave, &caller(who), &RequestMeta::default(), input)
        .await
        .unwrap_err()
}

/// The company switch `leave.half_day_enabled` through the settings API.
async fn set_switch(w: &World, on: bool) -> Result<(), AppError> {
    tenancy::settings::update_settings(
        w.db.app_user(),
        &caller(&w.owner),
        &RequestMeta::default(),
        &[tenancy::settings::SettingChange {
            key: "leave.half_day_enabled".into(),
            value: Some(json!(on)),
        }],
    )
    .await
    .map(|_| ())
}

/// The company switch. Off goes through the settings API. On is written as its row: the API refuses it until
/// attendance and payroll read the half (S2), and the rules of the request are tested here ahead of that.
async fn switch(w: &World, on: bool) {
    if !on {
        set_switch(w, false).await.unwrap();
        return;
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, 'boolean', $3) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind("leave.half_day_enabled")
    .bind(json!(true))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A new version of `code` from 1 December 2026: the version in force today with `half_day_allowed` as given.
async fn allow_halves(
    w: &World,
    code: &str,
    allowed: bool,
) -> Result<leave::types::LeaveType, AppError> {
    let current = leave::types::list(&w.leave, &caller(&w.hr))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.code == code)
        .unwrap();
    let input = leave::types::LeaveTypeVersionInput {
        half_day_allowed: Some(allowed),
        request_max_past_days: None,
        request_max_future_days: None,
        effective_from: date(12, 1),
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
    };
    leave::types::create_version(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        code,
        &input,
    )
    .await
}

/// The company's own type: full pay, one day a year, with or without half days.
fn company_type(code: &str, pay_bp: i32, half_days: bool) -> leave::types::LeaveTypeCreateInput {
    leave::types::LeaveTypeCreateInput {
        half_day_allowed: half_days,
        request_max_past_days: None,
        request_max_future_days: None,
        code: code.into(),
        name_ar: "مراجعة".into(),
        name_en: "Errand".into(),
        effective_from: date(1, 1),
        day_count: leave::law::DayCount::Calendar,
        pay_bp,
        max_days: None,
        max_days_per_year: Some(1),
        once_per_employment: false,
        min_service_days: 0,
        event_rule: leave::law::EventRule::None,
        paper_after_days: None,
        private: false,
        self_service: true,
        audience: None,
    }
}

/// The company switched on, the annual leave allows halves, and the staff member works Sunday to Thursday 08:00-16:00.
async fn half_day_world() -> World {
    let w = world().await;
    switch(&w, true).await;
    allow_halves(&w, "annual", true).await.unwrap();
    let sun_thu = pattern(&w, "SUN_THU", &SUN_THU).await;
    assign(&w, sun_thu, w.staff_employee, date(1, 1), None).await;
    w
}

async fn annual_balance(w: &World, employee: Uuid) -> LeaveBalance {
    leave::balances::get(&w.leave, &caller(&w.hr), employee, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|b| b.leave_type_code == "annual")
        .unwrap()
}

async fn approve(w: &World, request: &LeaveRequest) -> LeaveRequest {
    decide(w, &w.manager, request).await;
    decide(w, &w.hr, request).await;
    drain(w).await;
    let approved = reload(w, request).await;
    assert_eq!(approved.status, LeaveStatus::Approved);
    approved
}

/// Payroll without a run (the real port is tested in payroll).
struct NoRuns;

impl attendance::PayrollLocks for NoRuns {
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

impl PayRuns for NoRuns {
    fn with_days_of<'a>(
        &'a self,
        _: &'a mut db::TenantTx,
        _: LeaveDays<'a>,
        _: bool,
    ) -> PayRunsFuture<'a> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// Periods of one weekday of a pattern (ISO weekday 1 = Monday), as the pattern editor stores them.
async fn periods(w: &World, shift: Uuid, weekday: i16, spans: &[(&str, &str)]) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (seq, (from, to)) in (1_i16..).zip(spans) {
        sqlx::query(
            "INSERT INTO time_shift_periods (tenant_id, shift_id, weekday, seq, start_time, end_time, ends_next_day) \
             VALUES ($1, $2, $3, $4, $5::time, $6::time, false)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(shift)
        .bind(weekday)
        .bind(seq)
        .bind(*from)
        .bind(*to)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn half_days_need_the_company_switch_and_the_type_switch() {
    let w = world().await;
    let sun_thu = pattern(&w, "SUN_THU", &SUN_THU).await;
    assign(&w, sun_thu, w.staff_employee, date(1, 1), None).await;
    let first = half(None, monday(), DayPart::FirstHalf);
    let offered = |mine: leave::requests::MyLeave| {
        mine.requestable_types
            .into_iter()
            .find(|one| one.code == "annual")
            .unwrap()
            .half_day
    };

    // Off by default: nothing changes for a company that never switched it on.
    let error = refused(&w, &w.staff, &first).await;
    assert_eq!(field_codes(&error), coded("day_part", "HALF_DAY_DISABLED"));
    // The settings API does not switch it on before attendance and payroll read the half (S2): a half-day leave
    // would hide an absence in the other half of the day. Nothing is stored by the refused change.
    let error = set_switch(&w, true).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(
        field_codes(&error),
        coded("changes[0].value", "HALF_DAY_NEEDS_S2")
    );
    let error = refused(&w, &w.staff, &first).await;
    assert_eq!(field_codes(&error), coded("day_part", "HALF_DAY_DISABLED"));
    switch(&w, true).await;
    // The company allows half days; this type does not yet.
    let error = refused(&w, &w.staff, &first).await;
    assert_eq!(
        field_codes(&error),
        coded("day_part", "NOT_ALLOWED_FOR_TYPE")
    );
    assert!(!offered(
        leave::requests::me(&w.leave, &caller(&w.staff))
            .await
            .unwrap()
    ));

    let annual_type = allow_halves(&w, "annual", true).await.unwrap();
    assert!(annual_type.half_day_allowed);
    assert!(offered(
        leave::requests::me(&w.leave, &caller(&w.staff))
            .await
            .unwrap()
    ));
    // A half day is one date.
    let two_dates = LeaveRequestInput {
        day_part: Some(DayPart::FirstHalf),
        ..annual(None, monday(), date(12, 22))
    };
    let error = refused(&w, &w.staff, &two_dates).await;
    assert_eq!(field_codes(&error), coded("day_part", "NOT_ONE_DAY"));
    let sent = submit(&w, &w.staff, &first).await;
    assert_eq!((sent.days, sent.days_x100), (1, 50));

    // Switched off again: no new half day, and the type is not offered as one.
    switch(&w, false).await;
    let second = half(None, monday(), DayPart::SecondHalf);
    let error = refused(&w, &w.staff, &second).await;
    assert_eq!(field_codes(&error), coded("day_part", "HALF_DAY_DISABLED"));
    assert!(!offered(
        leave::requests::me(&w.leave, &caller(&w.staff))
            .await
            .unwrap()
    ));
    // The request that was sent stays as it is.
    assert_eq!(reload(&w, &sent).await.half_day, sent.half_day);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_first_half_takes_the_morning_of_the_shift_and_half_a_day_of_the_balance() {
    let w = half_day_world().await;
    let before = annual_balance(&w, w.staff_employee).await;

    // What the request dialog asks before the submit.
    let preview = leave::requests::day_count_of(
        &w.leave,
        &caller(&w.staff),
        "annual",
        monday(),
        monday(),
        None,
        None,
        Some(DayPart::FirstHalf),
    )
    .await
    .unwrap();
    assert_eq!((preview.days, preview.days_x100), (1, 50));
    assert_eq!(
        preview.half_day,
        shown(DayPart::FirstHalf, "08:00", "12:00")
    );
    let whole = leave::requests::day_count(
        &w.leave,
        &caller(&w.staff),
        "annual",
        monday(),
        monday(),
        None,
    )
    .await
    .unwrap();
    assert_eq!((whole.days_x100, whole.half_day), (100, None));

    // Card T-0253: a first-half request on a 08:00-16:00 shift covers 08:00-12:00 and takes 0.5 day.
    let first = submit(&w, &w.staff, &half(None, monday(), DayPart::FirstHalf)).await;
    assert_eq!((first.days, first.days_x100), (1, 50));
    assert_eq!(first.half_day, shown(DayPart::FirstHalf, "08:00", "12:00"));
    assert_eq!(first.counted_dates, Some(vec![monday()]));
    let waiting = annual_balance(&w, w.staff_employee).await;
    assert_eq!(
        (waiting.pending_x100, waiting.used_x100),
        (50, before.used_x100)
    );
    assert_eq!(waiting.available_x100, before.available_x100 - 50);

    let first = approve(&w, &first).await;
    assert_eq!(first.half_day, shown(DayPart::FirstHalf, "08:00", "12:00"));
    let taken = annual_balance(&w, w.staff_employee).await;
    assert_eq!(
        (taken.pending_x100, taken.used_x100),
        (0, before.used_x100 + 50)
    );
    assert_eq!(taken.available_x100, before.available_x100 - 50);

    // The same half again, and a whole day over it, are refused; the other half is a second request.
    let again = refused(&w, &w.staff, &half(None, monday(), DayPart::FirstHalf)).await;
    assert_eq!(again.code, ErrorCode::Conflict);
    assert_eq!(field_codes(&again), coded("start_date", "OVERLAPS"));
    let over = refused(&w, &w.staff, &annual(None, date(12, 20), date(12, 22))).await;
    assert_eq!(field_codes(&over), coded("start_date", "OVERLAPS"));
    let second = submit(&w, &w.staff, &half(None, monday(), DayPart::SecondHalf)).await;
    assert_eq!(
        second.half_day,
        shown(DayPart::SecondHalf, "12:00", "16:00")
    );
    approve(&w, &second).await;
    // Two halves of one day are one day.
    let both = annual_balance(&w, w.staff_employee).await;
    assert_eq!(both.used_x100, before.used_x100 + 100);
    assert_eq!(both.available_x100, before.available_x100 - 100);

    // HR takes the first half back: exactly half a day returns.
    let leave = w
        .leave
        .clone()
        .with_pay_runs(Arc::new(NoRuns))
        .with_settlements(Arc::new(NoSettlements));
    let seen = leave::cancel::preview(&leave, &caller(&w.hr), first.id)
        .await
        .unwrap();
    assert_eq!((seen.days, seen.days_x100), (1, 50));
    let balance = seen.balance.unwrap();
    assert_eq!(
        balance.available_after_x100 - balance.available_before_x100,
        50
    );
    let why = CancelLeaveInput {
        reason: "Entered for the wrong half".into(),
    };
    let gone = leave::cancel::cancel(
        &leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        first.id,
        &why,
    )
    .await
    .unwrap();
    assert_eq!(gone.status, LeaveStatus::Cancelled);
    let after = annual_balance(&w, w.staff_employee).await;
    assert_eq!(after.used_x100, before.used_x100 + 50);
    // The half is free again.
    submit(&w, &w.staff, &half(None, monday(), DayPart::FirstHalf)).await;
    w.db.drop_database().await;
}

/// T-0253 S2: the calendar port gives attendance an approved half with the hours the request stored, and a whole
/// day without any.
#[tokio::test]
async fn the_calendar_port_gives_attendance_the_half_and_its_hours() {
    use attendance::AbsenceCalendar;
    use attendance::half_leave::{LeaveDayPart, LeaveHalf};

    let w = half_day_world().await;
    let first = submit(&w, &w.staff, &half(None, monday(), DayPart::FirstHalf)).await;
    // Waiting for approval: not yet an approved leave of the day.
    let read = |w: &World| {
        let (db, tenant, staff) = (w.db.app_user().clone(), w.tenant, w.staff_employee);
        async move {
            let mut tx = db.begin_tenant(&tenant).await.unwrap();
            let spans = leave::calendar::LeaveCalendar
                .approved_leave(
                    &mut tx,
                    &[staff],
                    date(12, 1).as_naive(),
                    date(12, 31).as_naive(),
                )
                .await
                .unwrap();
            tx.rollback().await.unwrap();
            spans
        }
    };
    assert!(read(&w).await.is_empty());
    approve(&w, &first).await;
    let whole = submit(&w, &w.staff, &annual(None, date(12, 23), date(12, 24))).await;
    approve(&w, &whole).await;

    let spans = read(&w).await;
    assert_eq!(spans.len(), 2);
    // 08:00-12:00 of the 08:00-16:00 shift, in minutes from the midnight of the date.
    assert_eq!(
        (spans[0].start, spans[0].end),
        (monday().as_naive(), monday().as_naive())
    );
    assert_eq!(
        spans[0].half,
        Some(LeaveHalf {
            part: LeaveDayPart::FirstHalf,
            start_minute: 480,
            end_minute: 720,
        })
    );
    assert_eq!(spans[0].leave_type_code, "annual");
    assert_eq!(spans[1].start, date(12, 23).as_naive());
    assert_eq!(spans[1].half, None);

    // The other half approved too: two spans of the same date, the first half first.
    let second = submit(&w, &w.staff, &half(None, monday(), DayPart::SecondHalf)).await;
    approve(&w, &second).await;
    let spans = read(&w).await;
    let parts: Vec<_> = spans
        .iter()
        .filter(|span| span.start == monday().as_naive())
        .map(|span| {
            span.half
                .map(|half| (half.part, half.start_minute, half.end_minute))
        })
        .collect();
    assert_eq!(
        parts,
        [
            Some((LeaveDayPart::FirstHalf, 480, 720)),
            Some((LeaveDayPart::SecondHalf, 720, 960))
        ]
    );
    // A paid annual half is no unpaid leave.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let unpaid = leave::payroll::unpaid_days_x100(
        &mut tx,
        &[w.staff_employee],
        date(12, 1).as_naive(),
        date(12, 31).as_naive(),
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert!(unpaid.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_half_day_on_a_day_of_whole_day_leave_is_refused() {
    let w = half_day_world().await;
    let whole = submit(&w, &w.staff, &annual(None, date(12, 20), date(12, 22))).await;
    assert_eq!(whole.half_day, None);
    assert_eq!(whole.days_x100, i64::from(whole.days) * 100);
    for part in [DayPart::FirstHalf, DayPart::SecondHalf] {
        let error = refused(&w, &w.staff, &half(None, monday(), part)).await;
        assert_eq!(error.code, ErrorCode::Conflict);
        assert_eq!(field_codes(&error), coded("start_date", "OVERLAPS"));
    }
    // Next to it, on a day without leave, a half is taken.
    submit(&w, &w.staff, &half(None, date(12, 23), DayPart::SecondHalf)).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_day_without_a_shift_to_cut_is_refused_with_its_reason() {
    let w = half_day_world().await;
    // A rest day of his pattern (Friday), on a type counted either way.
    let error = refused(&w, &w.staff, &half(None, date(12, 25), DayPart::FirstHalf)).await;
    assert_eq!(field_codes(&error), coded("day_part", "NO_SHIFT_THAT_DAY"));
    // Nobody published a schedule for him.
    let nobody = employee(&w, "NOROSTER", Some(w.manager_employee)).await;
    let error = refused(&w, &w.hr, &half(Some(nobody), monday(), DayPart::FirstHalf)).await;
    assert_eq!(field_codes(&error), coded("day_part", "NO_SHIFT_THAT_DAY"));

    // A split day is cut at its break: the second work period is the second half.
    let split = pattern(&w, "SPLIT", &SUN_THU).await;
    periods(&w, split, 1, &[("08:00", "12:00"), ("16:00", "20:00")]).await;
    let evening = employee(&w, "SPLIT", Some(w.manager_employee)).await;
    assign(&w, split, evening, date(1, 1), None).await;
    let sent = submit(
        &w,
        &w.hr,
        &half(Some(evening), monday(), DayPart::SecondHalf),
    )
    .await;
    assert_eq!(sent.half_day, shown(DayPart::SecondHalf, "16:00", "20:00"));

    // Three work periods: no single place to cut.
    let three = pattern(&w, "THREE", &SUN_THU).await;
    periods(
        &w,
        three,
        1,
        &[("06:00", "09:00"), ("11:00", "14:00"), ("16:00", "19:00")],
    )
    .await;
    let busy = employee(&w, "THREE", Some(w.manager_employee)).await;
    assign(&w, three, busy, date(1, 1), None).await;
    let error = refused(&w, &w.hr, &half(Some(busy), monday(), DayPart::FirstHalf)).await;
    assert_eq!(
        field_codes(&error),
        coded("day_part", "MORE_THAN_TWO_PERIODS")
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn only_types_paid_in_full_without_tiers_or_events_allow_half_days() {
    let w = world().await;
    switch(&w, true).await;
    // Sick leave has pay tiers; marriage leave belongs to an event; unpaid leave is statutory and not annual.
    for code in ["sick", "marriage", "unpaid"] {
        let error = allow_halves(&w, code, true).await.unwrap_err();
        assert_eq!(
            field_codes(&error),
            coded("half_day_allowed", "NOT_ALLOWED"),
            "{code}"
        );
    }
    // Until payroll reads the half (T-0253 S2), a type that is not paid in full cannot allow it.
    let meta = RequestMeta::default();
    let error = leave::types::create_type(
        &w.leave,
        &caller(&w.hr),
        &meta,
        &company_type("co_unpaid_errand", 0, true),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        coded("half_day_allowed", "NEEDS_FULL_PAY")
    );
    let made = leave::types::create_type(
        &w.leave,
        &caller(&w.hr),
        &meta,
        &company_type("co_errand", leave::law::FULL_PAY_BP, true),
    )
    .await
    .unwrap();
    assert!(made.half_day_allowed);

    // The yearly limit of the type counts halves: one day a year is two halves, not two requests.
    let sun_thu = pattern(&w, "SUN_THU", &SUN_THU).await;
    assign(&w, sun_thu, w.staff_employee, date(1, 1), None).await;
    let errand = |day: CivilDate, part: Option<DayPart>| LeaveRequestInput {
        day_part: part,
        leave_type_code: "co_errand".into(),
        ..annual(None, day, day)
    };
    submit(&w, &w.staff, &errand(monday(), Some(DayPart::FirstHalf))).await;
    let error = refused(&w, &w.staff, &errand(date(12, 22), None)).await;
    assert_eq!(field_codes(&error), coded("end_date", "ABOVE_YEARLY_LIMIT"));
    assert_eq!(
        error.message,
        "The yearly limit of this leave type leaves 0.5 days in 2026."
    );
    submit(&w, &w.staff, &errand(monday(), Some(DayPart::SecondHalf))).await;
    let error = refused(
        &w,
        &w.staff,
        &errand(date(12, 22), Some(DayPart::FirstHalf)),
    )
    .await;
    assert_eq!(field_codes(&error), coded("end_date", "ABOVE_YEARLY_LIMIT"));
    w.db.drop_database().await;
}

/// (day_part, part_start_minute, part_end_minute) of a raw row.
type RawHalf = (Option<&'static str>, Option<i32>, Option<i32>);

/// A raw annual leave row of the staff member, as the runtime role may write it; returns the generated `days_x100`.
async fn insert_row(
    tx: &mut db::TenantTx,
    w: &World,
    start: &str,
    end: &str,
    days: i32,
    half: RawHalf,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
         end_date, days, pay_breakdown, day_part, part_start_minute, part_end_minute) \
         SELECT tenant_id, $2, id, code, $3::date, $4::date, $5, '[]', $6, $7, $8 \
         FROM leave_types WHERE tenant_id = $1 AND code = 'annual' LIMIT 1 RETURNING days_x100",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff_employee)
    .bind(start)
    .bind(end)
    .bind(days)
    .bind(half.0)
    .bind(half.1)
    .bind(half.2)
    .fetch_one(&mut **tx)
    .await
}

#[tokio::test]
async fn the_database_keeps_a_half_day_consistent_with_its_request() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    // The balance figure is generated: whole days times 100, a half day 50. Nothing is rounded.
    let morning: RawHalf = (Some("FIRST_HALF"), Some(480), Some(720));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let whole = insert_row(
        &mut tx,
        &w,
        "2026-12-27",
        "2026-12-29",
        3,
        (None, None, None),
    )
    .await
    .unwrap();
    let one_half = insert_row(&mut tx, &w, "2026-12-21", "2026-12-21", 1, morning)
        .await
        .unwrap();
    assert_eq!((whole, one_half), (300, 50));
    tx.commit().await.unwrap();

    // The same half of the same day twice.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = insert_row(&mut tx, &w, "2026-12-21", "2026-12-21", 1, morning)
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("leave_requests_one_half"),
        "{error}"
    );
    drop(tx);

    // A half over two dates, an unknown half, a half without its times, times without a half, an empty window and
    // one past the next day.
    let bad: [(&str, i32, RawHalf); 6] = [
        ("2026-12-23", 2, (Some("SECOND_HALF"), Some(720), Some(960))),
        ("2026-12-22", 1, (Some("MORNING"), Some(480), Some(720))),
        ("2026-12-22", 1, (Some("SECOND_HALF"), None, None)),
        ("2026-12-22", 1, (None, Some(480), Some(720))),
        ("2026-12-22", 1, (Some("SECOND_HALF"), Some(720), Some(720))),
        (
            "2026-12-22",
            1,
            (Some("SECOND_HALF"), Some(2000), Some(2881)),
        ),
    ];
    for (end, days, half) in bad {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let error = insert_row(&mut tx, &w, "2026-12-22", end, days, half)
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("leave_requests_day_part_check"),
            "{half:?}: {error}"
        );
    }

    // A type with pay tiers never allows half days, whatever writes the row.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query(
        "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, enabled, balance_rule, \
         day_count, pay_tiers, pay_bp, once_per_employment, min_service_days, half_day_allowed) \
         SELECT tenant_id, code, DATE '2027-06-01', name_ar, name_en, enabled, balance_rule, day_count, pay_tiers, \
                pay_bp, once_per_employment, min_service_days, true \
         FROM leave_types WHERE tenant_id = $1 AND code = 'sick' LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert!(
        error.to_string().contains("leave_types_half_day_check"),
        "{error}"
    );
    // The open transaction would keep the database from being dropped.
    drop(tx);
    w.db.drop_database().await;
}
