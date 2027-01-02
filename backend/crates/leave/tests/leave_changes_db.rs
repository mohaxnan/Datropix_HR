//! T-0153 against a real PostgreSQL (TestDb): an approved leave is cancelled, ended early, extended, and its return confirmed,
//! each through its own approval. The final dates count once in days, balance and attendance; what was in force before stays
//! readable. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{Datelike, Duration, NaiveDate, TimeZone, Utc, Weekday};
use db::testing::TestDb;
use jobs::{DomainEvent, Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use leave::Leave;
use leave::balances::LeaveBalance;
use leave::cancel::{
    CancelLeaveInput, LeaveDays, LeavePayRun, LeavePayRunStatus, PayRuns, PayRunsFuture,
};
use leave::changes::{
    self, ChangeFilter, LeaveChange, LeaveChangeInput, LeaveChangeKind, LeaveChangeNotApplied,
    LeaveChangePreview,
};
use leave::requests::{LeaveRequest, LeaveRequestInput, LeaveStatus};
use serde_json::{Value, json};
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
    staff_employee: Uuid,
}

/// Payroll with the run of December 2026 in a given state (the real one is tested in payroll).
struct Runs(LeavePayRunStatus);

impl attendance::PayrollLocks for Runs {
    fn locked<'a>(
        &'a self,
        _tx: &'a mut db::TenantTx,
        _legal_entities: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> attendance::CalendarFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }
}

impl PayRuns for Runs {
    fn with_days_of<'a>(
        &'a self,
        _: &'a mut db::TenantTx,
        days: LeaveDays<'a>,
        _: bool,
    ) -> PayRunsFuture<'a> {
        let run = LeavePayRun {
            run_id: Uuid::nil(),
            legal_entity_id: days.legal_entities[0],
            period_start: dec(1),
            period_end: dec(31),
            status: self.0,
        };
        Box::pin(async move { Ok(vec![run]) })
    }
}

/// The last working day in his final settlement that was sent or confirmed (the real ones are tested in eos).
struct Settled(Option<CivilDate>);

impl leave::cancel::Settlements for Settled {
    fn sent_to<'a>(
        &'a self,
        _: &'a mut db::TenantTx,
        _: Uuid,
        _: bool,
    ) -> leave::cancel::SettledFuture<'a> {
        let last = self.0.map(|day| day.as_naive());
        Box::pin(async move { Ok(last) })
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

fn dec(day: u32) -> CivilDate {
    CivilDate::from_ymd(2026, 12, day).unwrap()
}

fn page() -> PageRequest {
    PageRequest::new(None, None).unwrap()
}

/// (code, field, field code) of a refusal.
fn refusal<T: std::fmt::Debug>(answer: Result<T, AppError>) -> (ErrorCode, String, String) {
    let error = answer.unwrap_err();
    let detail = &error.details[0];
    (error.code, detail.field.clone(), detail.code.clone())
}

fn refused(code: ErrorCode, field: &str, detail: &str) -> (ErrorCode, String, String) {
    (code, field.to_owned(), detail.to_owned())
}

/// Today is Friday 2026-12-11; the weekend is Friday and Saturday.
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
    let mut employees = Vec::new();
    for (code, member) in [
        ("MGR", manager.membership_id),
        ("STAFF", staff.membership_id),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2019-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people::directory::seed_user_link(&mut tx, id, member)
            .await
            .unwrap();
        employees.push(id);
    }
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(employees[0])
        .bind(employees[1])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let leave = Leave::new(db.app_user().clone(), clock)
        .with_pay_runs(Arc::new(Runs(LeavePayRunStatus::Draft)))
        .with_settlements(Arc::new(Settled(None)));
    World {
        db,
        tenant,
        leave,
        owner,
        hr,
        manager,
        staff,
        staff_employee: employees[1],
    }
}

/// Runs the worker, with both decision jobs of leave, until the queue is empty.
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
    registry
        .register_job(
            leave::change_decision::DECISION_JOB,
            leave::change_decision::ChangeDecisionHandler {
                leave: w.leave.clone(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    for job in [
        leave::decision::DECISION_JOB,
        leave::change_decision::DECISION_JOB,
    ] {
        for event in [
            approvals::REQUEST_APPROVED,
            approvals::REQUEST_REJECTED,
            approvals::REQUEST_CANCELLED,
        ] {
            registry
                .subscribe(event, job.clone(), Retry::UpTo(3))
                .unwrap();
        }
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("leave-change-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// One decision on the step that waits, with the guard of leave as the api wires it.
async fn decide(
    w: &World,
    who: &Principal,
    approval_id: Uuid,
    decision: Decision,
) -> Result<(), AppError> {
    let guard = leave::change_decision::decide_guard(w.leave.clone());
    let of_new = leave::approval_check::settlement_guard(w.leave.clone());
    let engine = w.leave.approvals.clone();
    let engine = engine.with_decide_guard(guard).with_decide_guard(of_new);
    let detail = approvals::requests::get(&engine, &caller(&w.owner), approval_id).await?;
    let input = DecisionInput {
        decision,
        activation: detail.request.activation,
        comment: None,
    };
    approvals::requests::decide(&engine, &caller(who), &meta(), approval_id, &input)
        .await
        .map(|_| ())
}

/// The manager, then `hr`; then the jobs.
async fn approve_by(w: &World, hr: &Principal, approval_id: Uuid) {
    for who in [&w.manager, hr] {
        decide(w, who, approval_id, Decision::Approve)
            .await
            .unwrap();
    }
    drain(w).await;
}

async fn approve(w: &World, approval_id: Uuid) {
    approve_by(w, &w.hr, approval_id).await;
}

async fn reject(w: &World, who: &Principal, approval_id: Uuid) {
    decide(w, who, approval_id, Decision::Reject).await.unwrap();
    drain(w).await;
}

/// A new leave of the employee, sent by himself or by HR.
async fn ask(
    w: &World,
    who: &Principal,
    code: &str,
    (start, end): (CivilDate, CivilDate),
) -> Result<LeaveRequest, AppError> {
    let by_hr = who.membership_id != w.staff.membership_id;
    let input = LeaveRequestInput {
        day_part: None,
        outside_window_reason: None,
        employee_id: by_hr.then_some(w.staff_employee),
        leave_type_code: code.into(),
        start_date: start,
        end_date: end,
        note: None,
        paper_file_ids: Vec::new(),
        event_date: None,
    };
    leave::requests::submit(&w.leave, &caller(who), &meta(), &input).await
}

/// His own leave, sent and approved.
async fn approved(w: &World, code: &str, start: CivilDate, end: CivilDate) -> LeaveRequest {
    let sent = ask(w, &w.staff, code, (start, end)).await.unwrap();
    approve(w, sent.approval_request_id.unwrap()).await;
    let leave = seen_by(w, &w.staff, sent.id).await;
    assert_eq!(leave.status, LeaveStatus::Approved);
    leave
}

/// An approved leave of the past. Its approval request is a bare row, and its days are in no balance.
async fn past_leave(w: &World, code: &str, start: CivilDate, end: CivilDate) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let id = sqlx::query_scalar(
        "WITH a AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    SELECT tenant_id, id, $6, $2, gen_random_uuid(), 1, '[]', 1, 'owner' FROM approval_request_types \
                    WHERE tenant_id = $1 AND code = 'leave' RETURNING id) \
         INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at, approval_request_id) \
         SELECT t.tenant_id, $2, t.id, t.code, $4, $5, $5 - $4 + 1, '[]', 'APPROVED', now(), a.id \
         FROM leave_types t, a WHERE t.tenant_id = $1 AND t.code = $3 LIMIT 1 RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff_employee)
    .bind(code)
    .bind(start.as_naive())
    .bind(end.as_naive())
    .bind(w.staff.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn seen_by(w: &World, who: &Principal, id: Uuid) -> LeaveRequest {
    leave::requests::get(&w.leave, &caller(who), id)
        .await
        .unwrap()
}

fn change(kind: LeaveChangeKind) -> LeaveChangeInput {
    LeaveChangeInput {
        kind,
        return_date: None,
        end_date: None,
        reason: None,
    }
}

fn back_on(day: CivilDate) -> LeaveChangeInput {
    LeaveChangeInput {
        return_date: Some(day),
        ..change(LeaveChangeKind::EarlyReturn)
    }
}

fn until(day: CivilDate) -> LeaveChangeInput {
    LeaveChangeInput {
        end_date: Some(day),
        ..change(LeaveChangeKind::Extend)
    }
}

fn because(input: LeaveChangeInput) -> LeaveChangeInput {
    LeaveChangeInput {
        reason: Some("Synthetic reason".into()),
        ..input
    }
}

async fn send(
    w: &World,
    who: &Principal,
    id: Uuid,
    input: &LeaveChangeInput,
) -> Result<LeaveChange, AppError> {
    changes::submit(&w.leave, &caller(who), &meta(), id, input).await
}

async fn preview(
    w: &World,
    who: &Principal,
    id: Uuid,
    input: &LeaveChangeInput,
) -> Result<LeaveChangePreview, AppError> {
    changes::preview(&w.leave, &caller(who), id, input).await
}

async fn status_of(w: &World, sent: &LeaveChange) -> LeaveStatus {
    now_of(w, sent).await.status
}

async fn now_of(w: &World, sent: &LeaveChange) -> LeaveChange {
    changes::sheet(&w.leave, &caller(&w.staff), sent.leave_request_id)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.id == sent.id)
        .unwrap()
}

/// A second HR administrator: nobody approves what he sent himself.
async fn another_hr(w: &World) -> Principal {
    member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrAdmin,
    )
    .await
}

/// (recipient, params) of the notices of `kind`, oldest first.
async fn notices(w: &World, kind: &str) -> Vec<(Uuid, Value)> {
    let admin = w.db.admin_pool().await;
    let told = sqlx::query_as(
        "SELECT recipient_membership_id, params FROM notifications WHERE kind = $1 ORDER BY created_at, id",
    )
    .bind(kind)
    .fetch_all(&admin)
    .await
    .unwrap();
    admin.close().await;
    told
}

async fn annual(w: &World) -> LeaveBalance {
    leave::balances::get(&w.leave, &caller(&w.hr), w.staff_employee, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.leave_type_code == "annual")
        .unwrap()
}

/// (used, waiting) of his annual balance.
async fn taken(w: &World) -> (i64, i64) {
    let balance = annual(w).await;
    (balance.used_x100, balance.pending_x100)
}

/// The days of December on which attendance sees him on leave.
async fn days_away(w: &World) -> Vec<NaiveDate> {
    use attendance::AbsenceCalendar;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let spans = leave::calendar::LeaveCalendar
        .approved_leave(
            &mut tx,
            &[w.staff_employee],
            dec(1).as_naive(),
            dec(31).as_naive(),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut days: Vec<NaiveDate> = spans
        .iter()
        .flat_map(|span| span.start.iter_days().take_while(|day| *day <= span.end))
        .collect();
    days.sort_unstable();
    days
}

/// His check-in at 08:00.
async fn punch(w: &World, day: CivilDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, recorded_by_membership_id) \
         VALUES ($1, $2, ($3::date + TIME '08:00') AT TIME ZONE 'Asia/Riyadh', 'IN', 'MANUAL', $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff_employee)
    .bind(day.as_naive())
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn set(w: &World, key: &str, value: Option<Value>) {
    let change = tenancy::settings::SettingChange {
        key: key.into(),
        value,
    };
    tenancy::settings::update_settings(w.db.app_user(), &caller(&w.owner), &meta(), &[change])
        .await
        .unwrap();
}

/// He comes back in the middle: the days from then on are his again, once, and both versions of the leave are kept.
#[tokio::test]
async fn an_early_return_gives_the_days_back_once() {
    use LeaveChangeKind::{Cancel, EarlyReturn, Extend};
    let w = world().await;
    // Sunday 6 to Thursday 17: ten working days.
    let leave = approved(&w, "annual", dec(6), dec(17)).await;
    assert_eq!((leave.days_x100, taken(&w).await), (1000, (1000, 0)));
    assert_eq!(leave.follow_ups, [EarlyReturn, Extend]);
    let of_hr = seen_by(&w, &w.hr, leave.id).await.follow_ups;
    assert_eq!(of_hr, [Cancel, EarlyReturn, Extend]);

    // What is not in `follow_ups` is refused, and so are dates outside the leave.
    let cancel = because(change(Cancel));
    assert_eq!(
        refusal(send(&w, &w.staff, leave.id, &cancel).await),
        refused(ErrorCode::Conflict, "kind", "NOT_OPEN")
    );
    for day in [dec(6), dec(18)] {
        assert_eq!(
            refusal(send(&w, &w.staff, leave.id, &back_on(day)).await),
            refused(ErrorCode::ValidationFailed, "return_date", "OUT_OF_RANGE")
        );
    }
    // HR says why; the preview does not ask, and writes nothing.
    assert_eq!(
        refusal(send(&w, &w.hr, leave.id, &back_on(dec(14))).await),
        refused(ErrorCode::ValidationFailed, "reason", "REQUIRED")
    );
    let seen = preview(&w, &w.hr, leave.id, &back_on(dec(14)))
        .await
        .unwrap();
    assert_eq!(seen.end_date_after, Some(dec(13)));
    assert!(!seen.pay_may_differ, "the month is open");
    assert_eq!((seen.days_before_x100, seen.days_after_x100), (1000, 600));
    let balance = seen.balance.unwrap();
    assert_eq!(
        balance.available_after_x100 - balance.available_before_x100,
        400
    );
    assert_eq!(seen_by(&w, &w.staff, leave.id).await, leave);

    let sent = send(&w, &w.staff, leave.id, &back_on(dec(13)))
        .await
        .unwrap();
    assert_eq!(
        (sent.status, sent.days_change_x100, sent.end_date_after),
        (LeaveStatus::Pending, -500, Some(dec(12)))
    );
    let waiting = seen_by(&w, &w.staff, leave.id).await;
    assert_eq!((waiting.end_date, waiting.days_x100), (dec(17), 1000));
    assert_eq!(told_to_approver(&w, &sent).await, json!(false));
    assert_eq!(waiting.open_change.map(|one| one.id), Some(sent.id));
    assert!(waiting.follow_ups.is_empty());
    assert_eq!(
        refusal(send(&w, &w.hr, leave.id, &because(back_on(dec(14)))).await),
        refused(ErrorCode::Conflict, "kind", "CHANGE_OPEN")
    );

    approve(&w, sent.approval_request_id).await;
    let now = seen_by(&w, &w.staff, leave.id).await;
    assert_eq!((now.id, now.status), (leave.id, LeaveStatus::Approved));
    assert_eq!((now.end_date, now.days_x100), (dec(12), 500));
    assert_eq!(now.counted_dates.map(|dates| dates.len()), Some(5));
    assert_eq!(taken(&w).await, (500, 0));
    let away: Vec<NaiveDate> = (6..=12).map(|day| dec(day).as_naive()).collect();
    assert_eq!(days_away(&w).await, away);
    assert_eq!(status_of(&w, &sent).await, LeaveStatus::Approved);

    // The same event again moves nothing.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let event = json!({"request_id": sent.approval_request_id, "request_type_code": "leave_change",
        "module": "leave_change", "entity_ref": sent.id, "round": 1});
    jobs::publish(
        &mut tx,
        DomainEvent::new(approvals::REQUEST_APPROVED, event),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    drain(&w).await;
    assert_eq!(taken(&w).await, (500, 0));

    // The version before is kept, closed the moment the new one began; it is no second leave in any list.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (kept, end, joined): (Uuid, NaiveDate, bool) = sqlx::query_as(
        "SELECT k.id, k.end_date, k.cancelled_at = r.decided_at FROM leave_requests k \
         JOIN leave_requests r ON r.id = k.history_of_leave_id WHERE k.tenant_id = $1 AND r.id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(leave.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((end, joined), (dec(17).as_naive(), true));
    assert_eq!(seen_by(&w, &w.hr, kept).await.id, leave.id);
    let listed = leave::requests::list(&w.leave, &caller(&w.hr), &Default::default(), &page())
        .await
        .unwrap();
    assert_eq!(listed.items.len(), 1);

    // HR cancels what is left: the rest comes back, and nothing more.
    let other_hr = another_hr(&w).await;
    let sent = send(&w, &w.hr, leave.id, &cancel).await.unwrap();
    approve_by(&w, &other_hr, sent.approval_request_id).await;
    assert_eq!(taken(&w).await, (0, 0));
    assert!(days_away(&w).await.is_empty());
    w.db.drop_database().await;
}

/// An extension holds its days while it waits, gives them back when it is rejected, and is checked again at the last approval.
#[tokio::test]
async fn an_extension_holds_its_days_and_is_checked_again_at_the_last_approval() {
    let w = world().await;
    // Sunday 13 to Thursday 17; Sunday 20 is one working day more.
    let leave = approved(&w, "annual", dec(13), dec(17)).await;
    let first = send(&w, &w.staff, leave.id, &until(dec(20))).await.unwrap();
    assert_eq!(first.days_change_x100, 100);
    assert_eq!(taken(&w).await, (500, 100));
    reject(&w, &w.manager, first.approval_request_id).await;
    assert_eq!(taken(&w).await, (500, 0));
    assert_eq!(seen_by(&w, &w.staff, leave.id).await.end_date, dec(17));
    // Friday and Saturday add no working day.
    assert_eq!(
        refusal(send(&w, &w.staff, leave.id, &until(dec(19))).await),
        refused(ErrorCode::ValidationFailed, "end_date", "NO_LEAVE_DAYS")
    );

    let second = send(&w, &w.staff, leave.id, &until(dec(21))).await.unwrap();
    let approval = second.approval_request_id;
    decide(&w, &w.manager, approval, Decision::Approve)
        .await
        .unwrap();
    // Another leave is approved on one of these days meanwhile.
    past_leave(&w, "unpaid", dec(21), dec(22)).await;
    assert_eq!(
        refusal(decide(&w, &w.hr, approval, Decision::Approve).await),
        refused(
            ErrorCode::Conflict,
            "request_id",
            leave::change_decision::LEAVE_OVERLAPS
        )
    );
    // It is not stuck: it can be rejected, and a shorter one sent.
    reject(&w, &w.hr, approval).await;
    let third = send(&w, &w.staff, leave.id, &until(dec(20))).await.unwrap();
    approve(&w, third.approval_request_id).await;
    let longer = seen_by(&w, &w.staff, leave.id).await;
    assert_eq!((longer.end_date, longer.days_x100), (dec(20), 600));
    assert_eq!(taken(&w).await, (600, 0));
    let filter = ChangeFilter {
        status: Some(LeaveStatus::Rejected),
        ..ChangeFilter::default()
    };
    let of_team = changes::list(&w.leave, &caller(&w.manager), filter, &page())
        .await
        .unwrap();
    assert_eq!(of_team.items.len(), 2);
    w.db.drop_database().await;
}

/// HR takes the leave back while a change of it waits: the change and its approval request are closed with it.
#[tokio::test]
async fn a_direct_take_back_closes_the_change_that_waits() {
    let w = world().await;
    let leave = approved(&w, "annual", dec(13), dec(17)).await;
    let waiting = send(&w, &w.staff, leave.id, &until(dec(20))).await.unwrap();
    let why = CancelLeaveInput {
        reason: "Synthetic reason".into(),
    };
    leave::cancel::cancel(&w.leave, &caller(&w.hr), &meta(), leave.id, &why)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(status_of(&w, &waiting).await, LeaveStatus::Cancelled);
    let approval = approvals::requests::get(
        &w.leave.approvals,
        &caller(&w.owner),
        waiting.approval_request_id,
    )
    .await
    .unwrap();
    assert_eq!(approval.request.status, RequestStatus::Cancelled);
    // It was the manager's turn: he still opens it and reads that it is over (T-0290).
    let read = async |who: &Principal, id: Uuid| {
        approvals::requests::get(&w.leave.approvals, &caller(who), id).await
    };
    let his = read(&w.manager, waiting.approval_request_id).await.unwrap();
    assert_eq!(his.request.status, RequestStatus::Cancelled);
    assert!(!his.can_decide && !his.facts_withheld);
    let last = his.history.last().unwrap();
    assert_eq!(last.reason.as_deref(), Some("leave_taken_back"));

    // Another manager from now on: nobody asked him, and the one who was asked keeps it (q1207-1).
    let next = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let his_record: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
           nationality, gender, hire_date, legal_entity_id) \
         SELECT tenant_id, 'MGR2', first_name_ar, family_name_ar, first_name_en, family_name_en, nationality, gender, hire_date, \
           legal_entity_id FROM employees WHERE id = $1 RETURNING id",
    )
    .bind(w.staff_employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, his_record, next.membership_id)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $1 WHERE id = $2")
        .bind(his_record)
        .bind(w.staff_employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let refused_to_him = read(&next, waiting.approval_request_id).await;
    assert_eq!(refused_to_him.unwrap_err().code, ErrorCode::Forbidden);
    assert!(read(&w.manager, waiting.approval_request_id).await.is_ok());
    assert_eq!(taken(&w).await, (0, 0));
    assert_eq!(
        refusal(send(&w, &w.staff, leave.id, &until(dec(20))).await),
        refused(ErrorCode::Conflict, "status", "NOT_APPROVED")
    );
    w.db.drop_database().await;
}

/// He cancels before the first day, through the chain. His manager reads the leave of his team and changes none.
#[tokio::test]
async fn the_employee_cancels_a_leave_that_has_not_begun() {
    let w = world().await;
    let leave = approved(&w, "annual", dec(13), dec(17)).await;
    let bare = change(LeaveChangeKind::Cancel);
    assert_eq!(
        refusal(send(&w, &w.staff, leave.id, &bare).await),
        refused(ErrorCode::ValidationFailed, "reason", "REQUIRED")
    );
    let sent = send(&w, &w.staff, leave.id, &because(bare.clone()))
        .await
        .unwrap();
    approve(&w, sent.approval_request_id).await;
    let gone = seen_by(&w, &w.staff, leave.id).await;
    assert_eq!(gone.status, LeaveStatus::Cancelled);
    assert!(gone.cancellation.is_some() && gone.follow_ups.is_empty());
    assert_eq!(taken(&w).await, (0, 0));
    assert!(days_away(&w).await.is_empty());

    let other = approved(&w, "annual", dec(13), dec(17)).await;
    let of_manager = seen_by(&w, &w.manager, other.id).await.follow_ups;
    assert!(of_manager.is_empty());
    let answer = send(&w, &w.manager, other.id, &because(bare)).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// `pay_may_differ` of the approval request of a change (q1182-5).
async fn told_to_approver(w: &World, sent: &LeaveChange) -> Value {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar("SELECT facts -> 'pay_may_differ' FROM approval_requests WHERE id = $1")
        .bind(sent.approval_request_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

/// A locked month: unpaid leave changes and the run is named, because payroll lists the difference; sick leave is refused, because
/// nothing would show it.
#[tokio::test]
async fn a_locked_month_is_named_or_the_change_is_refused() {
    let mut w = world().await;
    let locked = Arc::new(Runs(LeavePayRunStatus::Locked));
    w.leave = w.leave.clone().with_pay_runs(locked);
    let unpaid = past_leave(&w, "unpaid", dec(1), dec(5)).await;
    let sick = past_leave(&w, "sick", dec(7), dec(13)).await;
    let input = because(back_on(dec(3)));
    let seen = preview(&w, &w.hr, unpaid, &input).await.unwrap();
    assert_eq!(seen.pay_runs[0].status, LeavePayRunStatus::Locked);
    assert!(seen.pay_may_differ);
    assert!(seen.balance.is_none());
    let sent = send(&w, &w.hr, unpaid, &input).await.unwrap();
    assert_eq!(told_to_approver(&w, &sent).await, json!(true));
    assert_eq!(
        refusal(send(&w, &w.hr, sick, &because(back_on(dec(10)))).await),
        refused(ErrorCode::Conflict, "pay_run", "PAYROLL_LOCKED")
    );
    w.db.drop_database().await;
}

/// The company asks for the confirmation after the leave types it chose. Leave that ended before it asked is left alone; after it, the
/// first punch sends the confirmation once, a rejected one is sent again only by a person, and the confirmed day stays.
#[tokio::test]
async fn the_first_punch_sends_the_confirmation_once() {
    let mut w = world().await;
    past_leave(&w, "annual", dec(6), dec(8)).await;
    set(&w, "leave.return_confirmation_required", Some(json!(true))).await;
    // The database wrote that time, so this leave lies after it.
    let first = Utc::now().date_naive() + Duration::days(5);
    let day = |n: i64| CivilDate::from_naive(first + Duration::days(n));
    let leave = past_leave(&w, "annual", day(0), day(3)).await;
    let later = Arc::new(FakeClock::new(Utc::now() + Duration::days(25)));
    w.leave = Leave::new(w.db.app_user().clone(), later)
        .with_pay_runs(Arc::new(Runs(LeavePayRunStatus::Draft)))
        .with_settlements(Arc::new(Settled(None)));
    let w = w;
    let missing = async |who: &Principal| {
        leave::returns::not_back(&w.leave, &caller(who), &page())
            .await
            .unwrap()
            .items
    };

    set(
        &w,
        "leave.return_confirmation_types",
        Some(json!(["unpaid"])),
    )
    .await;
    assert!(missing(&w.hr).await.is_empty(), "a type nobody asks after");
    set(&w, "leave.return_confirmation_types", None).await;
    let found = missing(&w.manager).await;
    assert_eq!(found.len(), 1, "not the one from before");
    assert_eq!(found[0].leave_request_id, leave);
    assert_eq!(found[0].first_punch_on, None);

    let punched = async || {
        leave::returns::confirm_first_punches(&w.leave, &ACCESS, &w.tenant)
            .await
            .unwrap()
    };
    assert_eq!(punched().await, 0, "no punch yet");
    punch(&w, day(6)).await;
    assert_eq!(punched().await, 1);
    assert_eq!(punched().await, 0);
    let sheet = changes::sheet(&w.leave, &caller(&w.staff), leave)
        .await
        .unwrap();
    let asked = &sheet.items[0];
    assert!(asked.opened_by_punch);
    assert_eq!(asked.kind, LeaveChangeKind::ConfirmReturn);
    assert_eq!(asked.return_date, Some(day(6)));
    assert_eq!(asked.requested_by_membership_id, w.staff.membership_id);

    reject(&w, &w.manager, asked.approval_request_id).await;
    assert_eq!(punched().await, 0, "a punch asks once");
    let by_hand = LeaveChangeInput {
        return_date: Some(day(5)),
        ..change(LeaveChangeKind::ConfirmReturn)
    };
    let again = send(&w, &w.staff, leave, &by_hand).await.unwrap();
    approve(&w, again.approval_request_id).await;
    let confirmed = seen_by(&w, &w.staff, leave).await;
    assert_eq!(confirmed.returned_on, Some(day(5)));
    assert_eq!(confirmed.end_date, day(3));
    assert!(missing(&w.hr).await.is_empty());
    w.db.drop_database().await;
}

/// The database keeps the promises by itself: no last day moves without its earlier version, one change waits at a time, and a
/// decided one stays.
#[tokio::test]
async fn the_database_refuses_what_the_module_never_writes() {
    let w = world().await;
    let leave = approved(&w, "annual", dec(13), dec(17)).await;
    let first = send(&w, &w.staff, leave.id, &until(dec(20))).await.unwrap();
    let state = async |statement: &'static str, id: Uuid| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        let code = error.as_database_error().unwrap().code();
        code.unwrap().into_owned()
    };
    let moved = "UPDATE leave_requests SET end_date = end_date + 1, decided_at = now() WHERE tenant_id = $1 AND id = $2";
    assert_eq!(state(moved, leave.id).await, "23514");
    let second = "INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, \
         end_date_after, days_change_x100, approval_request_id, requested_by_membership_id) \
         SELECT tenant_id, leave_request_id, employee_id, kind, end_date_before, end_date_after, days_change_x100, \
         approval_request_id, requested_by_membership_id FROM leave_changes WHERE tenant_id = $1 AND id = $2";
    assert_eq!(state(second, first.id).await, "23505");
    // The id comes from the database, and the change keeps the approval request it was sent with.
    let own_id = "INSERT INTO leave_changes (id, tenant_id) VALUES ($2, $1)";
    assert_eq!(state(own_id, first.id).await, "42501");
    let unlinked =
        "UPDATE leave_changes SET approval_request_id = NULL WHERE tenant_id = $1 AND id = $2";
    assert_eq!(state(unlinked, first.id).await, "23514");
    reject(&w, &w.manager, first.approval_request_id).await;
    let revived = "UPDATE leave_changes SET status = 'APPROVED' WHERE tenant_id = $1 AND id = $2";
    assert_eq!(state(revived, first.id).await, "23514");
    w.db.drop_database().await;
}

/// Two leaves in a row: he comes back from the second, so one punch sends one confirmation, as the list names one leave (q1176-3).
#[tokio::test]
async fn one_punch_after_two_leaves_in_a_row_confirms_the_second() {
    let mut w = world().await;
    set(&w, "leave.return_confirmation_required", Some(json!(true))).await;
    let first = Utc::now().date_naive() + Duration::days(5);
    let day = |n: i64| CivilDate::from_naive(first + Duration::days(n));
    let before = past_leave(&w, "annual", day(0), day(3)).await;
    let last = past_leave(&w, "annual", day(4), day(7)).await;
    let later = Arc::new(FakeClock::new(Utc::now() + Duration::days(25)));
    w.leave = Leave::new(w.db.app_user().clone(), later)
        .with_pay_runs(Arc::new(Runs(LeavePayRunStatus::Draft)))
        .with_settlements(Arc::new(Settled(None)));
    punch(&w, day(10)).await;
    let listed = leave::returns::not_back(&w.leave, &caller(&w.hr), &page())
        .await
        .unwrap();
    let listed: Vec<Uuid> = listed
        .items
        .iter()
        .map(|one| one.leave_request_id)
        .collect();
    assert_eq!(listed, [last]);
    for sent in [1, 0] {
        let found = leave::returns::confirm_first_punches(&w.leave, &ACCESS, &w.tenant).await;
        assert_eq!(found.unwrap(), sent);
    }
    for (leave, asked) in [(before, 0), (last, 1)] {
        let sheet = changes::sheet(&w.leave, &caller(&w.staff), leave)
            .await
            .unwrap();
        assert_eq!(sheet.items.len(), asked);
    }
    w.db.drop_database().await;
}

/// HR changes his leave: each applied change is told to him with its own day. His own change and a rejected one are not.
#[tokio::test]
async fn he_is_told_what_hr_changed_in_his_leave() {
    let w = world().await;
    let other_hr = another_hr(&w).await;
    let leave = approved(&w, "annual", dec(6), dec(17)).await;
    let own = send(&w, &w.staff, leave.id, &until(dec(20))).await.unwrap();
    approve(&w, own.approval_request_id).await;
    let refused = send(&w, &w.hr, leave.id, &because(until(dec(22))))
        .await
        .unwrap();
    reject(&w, &w.manager, refused.approval_request_id).await;
    assert!(notices(&w, "LEAVE_CHANGED").await.is_empty());

    for input in [until(dec(21)), until(dec(23)), back_on(dec(15))] {
        let sent = send(&w, &w.hr, leave.id, &because(input)).await.unwrap();
        approve_by(&w, &other_hr, sent.approval_request_id).await;
    }
    let him = w.staff.membership_id;
    assert_eq!(
        notices(&w, "LEAVE_CHANGED").await,
        [
            (him, json!({"due_date": "2026-12-21", "state": "EXTEND"})),
            (him, json!({"due_date": "2026-12-23", "state": "EXTEND"})),
            (
                him,
                json!({"due_date": "2026-12-15", "state": "EARLY_RETURN"})
            ),
        ]
    );
    w.db.drop_database().await;
}

/// The month is locked after the last approval and before the job: the sick leave stays, the change says why, and HR, who asked for it,
/// and he are told (q0184-1).
#[tokio::test]
async fn a_month_locked_before_the_job_keeps_the_sick_leave() {
    let mut w = world().await;
    let other_hr = another_hr(&w).await;
    let sick = past_leave(&w, "sick", dec(7), dec(13)).await;
    let sent = send(&w, &w.hr, sick, &because(back_on(dec(10))))
        .await
        .unwrap();
    for who in [&w.manager, &other_hr] {
        decide(&w, who, sent.approval_request_id, Decision::Approve)
            .await
            .unwrap();
    }
    let locked = Arc::new(Runs(LeavePayRunStatus::Locked));
    w.leave = w.leave.clone().with_pay_runs(locked);
    drain(&w).await;

    let leave = seen_by(&w, &w.hr, sick).await;
    assert_eq!(
        (leave.status, leave.end_date),
        (LeaveStatus::Approved, dec(13))
    );
    assert_eq!(leave.returned_on, None);
    assert!(leave.open_change.is_none(), "nothing waits any more");
    let closed = now_of(&w, &sent).await;
    assert_eq!(closed.status, LeaveStatus::Cancelled);
    assert_eq!(
        closed.not_applied,
        Some(LeaveChangeNotApplied::PayrollLocked)
    );
    let told = notices(&w, "LEAVE_CHANGE_NOT_APPLIED").await;
    let mut who: Vec<Uuid> = told.iter().map(|(member, _)| *member).collect();
    // The owner holds every permission, that of the HR alerts too.
    let mut expected = vec![
        w.owner.membership_id,
        w.hr.membership_id,
        other_hr.membership_id,
        w.staff.membership_id,
    ];
    who.sort_unstable();
    expected.sort_unstable();
    assert_eq!(who, expected);
    for (_, params) in &told {
        assert_eq!(
            params,
            &json!({"due_date": "2026-12-07", "state": "PAYROLL_LOCKED"})
        );
    }
    assert!(notices(&w, "LEAVE_CHANGED").await.is_empty());
    w.db.drop_database().await;
}

/// A final settlement that was sent or confirmed counted the leave, and nothing would show the difference: no change of it is sent, approved
/// or applied, and HR does not take it back.
#[tokio::test]
async fn a_leave_that_a_final_settlement_counted_stays() {
    let mut w = world().await;
    let settled = |w: &World, last: Option<CivilDate>| {
        w.leave.clone().with_settlements(Arc::new(Settled(last)))
    };
    let annual = approved(&w, "annual", dec(13), dec(17)).await;
    let unpaid = past_leave(&w, "unpaid", dec(27), dec(29)).await;
    let cancel = because(change(LeaveChangeKind::Cancel));
    let why = CancelLeaveInput {
        reason: "Synthetic reason".into(),
    };
    let no = || refused(ErrorCode::Conflict, "settlement", "SETTLED");
    let hr = caller(&w.hr);

    // A day before its last day, and a last day before the leave: the balance that was paid holds the later days too.
    for last in [dec(15), dec(10)] {
        w.leave = settled(&w, Some(last));
        assert_eq!(refusal(preview(&w, &w.hr, annual.id, &cancel).await), no());
        assert_eq!(refusal(send(&w, &w.hr, annual.id, &cancel).await), no());
        assert_eq!(
            refusal(send(&w, &w.staff, annual.id, &until(dec(20))).await),
            no()
        );
        let seen = leave::cancel::preview(&w.leave, &hr, annual.id).await;
        assert_eq!(refusal(seen), no());
        let gone = leave::cancel::cancel(&w.leave, &hr, &meta(), annual.id, &why).await;
        assert_eq!(refusal(gone), no());
    }
    // Unpaid leave after the last working day is in no amount.
    preview(&w, &w.hr, unpaid, &cancel).await.unwrap();
    w.leave = settled(&w, Some(dec(27)));
    assert_eq!(refusal(preview(&w, &w.hr, unpaid, &cancel).await), no());

    // The settlement of an earlier service: he was hired again in 2019.
    w.leave = settled(&w, CivilDate::from_ymd(2018, 12, 31));
    let sent = send(&w, &w.staff, annual.id, &cancel).await.unwrap();
    let request = sent.approval_request_id;
    decide(&w, &w.manager, request, Decision::Approve)
        .await
        .unwrap();
    // It is sent before the last approval, and then before the job.
    w.leave = settled(&w, Some(dec(15)));
    assert_eq!(
        refusal(decide(&w, &w.hr, request, Decision::Approve).await),
        refused(ErrorCode::Conflict, "request_id", "SETTLED")
    );
    w.leave = settled(&w, None);
    decide(&w, &w.hr, request, Decision::Approve).await.unwrap();
    w.leave = settled(&w, Some(dec(15)));
    drain(&w).await;
    let closed = now_of(&w, &sent).await;
    assert_eq!(
        (closed.status, closed.not_applied),
        (
            LeaveStatus::Cancelled,
            Some(LeaveChangeNotApplied::PayrollLocked)
        )
    );
    assert!(!notices(&w, "LEAVE_CHANGE_NOT_APPLIED").await.is_empty());
    let stands = seen_by(&w, &w.hr, annual.id).await;
    assert_eq!(
        (stands.status, stands.end_date),
        (LeaveStatus::Approved, dec(17))
    );
    w.db.drop_database().await;
}

/// q1190-2: a new leave follows the same rule, whoever sends it, and again at its last approval.
#[tokio::test]
async fn a_new_leave_on_settled_days_is_refused() {
    let mut w = world().await;
    let settled = |w: &World, last: Option<CivilDate>| {
        w.leave.clone().with_settlements(Arc::new(Settled(last)))
    };
    let no = || refused(ErrorCode::Conflict, "settlement", "SETTLED");
    let week = (dec(13), dec(17));

    for last in [dec(15), dec(10)] {
        w.leave = settled(&w, Some(last));
        for who in [&w.staff, &w.hr] {
            assert_eq!(refusal(ask(&w, who, "annual", week).await), no());
        }
    }
    // Unpaid leave: only up to the last working day.
    ask(&w, &w.hr, "unpaid", (dec(27), dec(29))).await.unwrap();
    w.leave = settled(&w, Some(dec(20)));
    let days = (dec(20), dec(22));
    assert_eq!(refusal(ask(&w, &w.hr, "unpaid", days).await), no());

    // The settlement of an earlier service: he was hired again in 2019.
    w.leave = settled(&w, CivilDate::from_ymd(2018, 12, 31));
    let sent = ask(&w, &w.staff, "annual", week).await.unwrap();
    let request = sent.approval_request_id.unwrap();
    // A settlement is sent before the last approval.
    w.leave = settled(&w, Some(dec(15)));
    decide(&w, &w.manager, request, Decision::Approve)
        .await
        .unwrap();
    assert_eq!(
        refusal(decide(&w, &w.hr, request, Decision::Approve).await),
        refused(ErrorCode::Conflict, "request_id", "SETTLED")
    );
    // It came back: then the leave is approved.
    w.leave = settled(&w, None);
    decide(&w, &w.hr, request, Decision::Approve).await.unwrap();
    drain(&w).await;
    assert_eq!(
        seen_by(&w, &w.staff, sent.id).await.status,
        LeaveStatus::Approved
    );
    w.db.drop_database().await;
}

/// The days of December a leave counts, by hand: no Friday, no Saturday.
fn work_days(start: CivilDate, end: CivilDate) -> i64 {
    let days = start
        .as_naive()
        .iter_days()
        .take_while(|day| *day <= end.as_naive())
        .filter(|day| !matches!(day.weekday(), Weekday::Fri | Weekday::Sat))
        .count();
    i64::try_from(days).unwrap()
}

/// A repeatable series of numbers, so that a failure can be run again.
struct Series(u64);

impl Series {
    /// 0 to `below` - 1.
    fn next(&mut self, below: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u32::try_from((self.0 >> 33) % u64::from(below)).unwrap()
    }
}

/// Whatever is asked for, by whom, in which order, approved or rejected: after every step the balance and attendance are those of the leave
/// as it stands, as if it had been sent with these dates.
#[tokio::test]
async fn after_any_order_of_changes_the_balance_is_that_of_the_final_dates() {
    use LeaveChangeKind::{Cancel, ConfirmReturn, EarlyReturn, Extend};
    const FIRST: u32 = 6;
    let w = world().await;
    let other_hr = another_hr(&w).await;
    for seed in [3, 17, 2026] {
        let mut series = Series(seed);
        let mut leave = approved(&w, "annual", dec(FIRST), dec(17)).await;
        let mut history = Vec::new();
        for _ in 0..8 {
            let by_hr = series.next(2) == 0;
            let who = if by_hr { &w.hr } else { &w.staff };
            let end = leave.end_date.as_naive().day();
            // What the server offers him and December has room for; cancelling only now and then.
            let open: Vec<LeaveChangeKind> = seen_by(&w, who, leave.id)
                .await
                .follow_ups
                .into_iter()
                .filter(|kind| match kind {
                    Cancel => leave.returned_on.is_some() || series.next(4) == 0,
                    Extend => end < 31,
                    EarlyReturn | ConfirmReturn => true,
                })
                .collect();
            if open.is_empty() {
                continue;
            }
            let count = u32::try_from(open.len()).unwrap();
            let kind = open[usize::try_from(series.next(count)).unwrap()];
            let (input, end_after) = match kind {
                Cancel => (change(Cancel), None),
                Extend => {
                    let day = (end + 1 + series.next(4)).min(31);
                    (until(dec(day)), Some(dec(day)))
                }
                EarlyReturn => {
                    let day = FIRST + 1 + series.next(end - FIRST);
                    (back_on(dec(day)), Some(dec(day - 1)))
                }
                ConfirmReturn => panic!("nobody asks for it here"),
            };
            history.push((by_hr, kind, end_after));
            let before = work_days(leave.start_date, leave.end_date);
            let after = end_after.map_or(0, |day| work_days(leave.start_date, day));
            let answer = send(&w, who, leave.id, &because(input)).await;
            if kind == Extend && after == before {
                assert_eq!(
                    refusal(answer),
                    refused(ErrorCode::ValidationFailed, "end_date", "NO_LEAVE_DAYS"),
                    "{seed}: {history:?}"
                );
                continue;
            }
            let sent = answer.unwrap_or_else(|error| panic!("{seed}: {history:?}: {error:?}"));
            // Only a longer leave holds days while it waits.
            assert_eq!(
                taken(&w).await,
                (before * 100, (after - before).max(0) * 100),
                "{seed}: {history:?}"
            );
            if series.next(4) == 0 {
                reject(&w, &w.manager, sent.approval_request_id).await;
            } else {
                approve_by(&w, &other_hr, sent.approval_request_id).await;
            }
            leave = seen_by(&w, &w.staff, leave.id).await;
            if leave.status == LeaveStatus::Cancelled {
                assert_eq!(taken(&w).await, (0, 0), "{seed}: {history:?}");
                assert!(days_away(&w).await.is_empty(), "{seed}: {history:?}");
                leave = approved(&w, "annual", dec(FIRST), dec(17)).await;
            }
            let days = work_days(leave.start_date, leave.end_date);
            assert_eq!(leave.days_x100, days * 100, "{seed}: {history:?}");
            assert_eq!(taken(&w).await, (days * 100, 0), "{seed}: {history:?}");
            let last = leave.end_date.as_naive().day();
            let away: Vec<NaiveDate> = (FIRST..=last).map(|day| dec(day).as_naive()).collect();
            assert_eq!(days_away(&w).await, away, "{seed}: {history:?}");
        }
        assert!(history.len() > 2, "{seed}: {history:?}");
        // The next series starts from nothing.
        let sent = send(&w, &w.hr, leave.id, &because(change(Cancel)))
            .await
            .unwrap();
        approve_by(&w, &other_hr, sent.approval_request_id).await;
        assert_eq!(taken(&w).await, (0, 0));
    }
    w.db.drop_database().await;
}
