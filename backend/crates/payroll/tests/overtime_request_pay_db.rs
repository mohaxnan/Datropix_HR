//! T-0207 slice 2 against a real PostgreSQL (TestDb): an overtime hour is paid once, whatever of request, sheet
//! and entry by hand speaks of it, on a work day, a rest day and a holiday, also after a recalculation, after the request was taken back, and in the
//! salary after the one that was locked. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use attendance::Attendance;
use attendance::compute::local_instant;
use attendance::overtime_request::{
    self, OvertimeRequestInput, OvertimeRequestStatus, OvertimeRequestWithdrawInput,
};
use attendance::sheet::{
    self, DifferenceFilter, FactDays, ItemFilter, SheetConfirmInput, SheetDecisionCode,
    SheetDecisionInput, SheetDecisionsInput, SheetDifference, SheetDifferenceAction,
    SheetDifferenceCause, SheetDifferenceInput, SheetDifferenceStatus, SheetItem, SheetItemType,
    SheetReopenInput,
};
use attendance::shifts::ShiftInput;
use audit::RequestMeta;
use chrono::{Datelike, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use db::testing::TestDb;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, FakeClock, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::payslips::Payslip;
use payroll::runs::{PayrollRun, PayrollRunInput, RunEntryInput};
use payroll::time_locks::LockedMonths;
use serde_json::json;
use uuid::Uuid;

/// T-0244 S5: `payroll::runs::create`, also behind an earlier month that is still open (409 PREVIOUS_UNCLOSED) or
/// before the latest month (409 EARLIER_THAN_LATEST). These tests need several open months at once, or build months
/// newest first, as a reopened month or the release before S5 leaves them; such a run is written as `runs::create`
/// writes it. Every other answer is passed on.
async fn create_run(
    module: &payroll::Payroll,
    by: &access::Caller<'_>,
    meta: &audit::RequestMeta,
    input: &payroll::runs::PayrollRunInput,
) -> Result<payroll::runs::PayrollRun, kernel::AppError> {
    match payroll::runs::create(module, by, meta, input).await {
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let tenant = by.principal.tenant;
            let mut tx = module.database().begin_tenant(&tenant).await.unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*tenant.tenant_id.as_uuid())
            .bind(input.legal_entity_id)
            .bind(format!("{}-01", input.month))
            .bind(by.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            payroll::runs::get(module, by, id).await
        }
        other => other,
    }
}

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
const MONTH: &str = "2026-11";
const REASON: &str = "Synthetic reason text";
const DIFFERENCE: &str = "ATTENDANCE_DIFFERENCE_2026_11";
/// An hour of overtime is 25.00 + half of 20.83; the amounts are rounded once, at the line.
const ONE_HOUR: i64 = 3_542;
const TWO_HOURS: i64 = 7_083;

/// Two people who earn 5 000 + 1 000 housing for 40 hours in 5 days and worked 08:00-17:00 on every work day
/// of November 2026, and until 19:00 on Thu 12. Today is Fri 11 December.
struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    time: Attendance,
    owner: Principal,
    hr: Principal,
    entity: Uuid,
    first: Uuid,
    second: Uuid,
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

fn nov(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
}

async fn employee(tx: &mut db::TenantTx, entity: Uuid, code: &str) -> Uuid {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) RETURNING id",
    )
    .bind(tenant)
    .bind(code)
    .bind(entity)
    .fetch_one(&mut **tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 500000, 100000)",
    )
    .bind(tenant)
    .bind(id)
    .execute(&mut **tx)
    .await
    .unwrap();
    for day in (1..=30).filter(|d| !matches!(nov(*d).weekday(), Weekday::Fri | Weekday::Sat)) {
        let end = if day == 12 { 19 } else { 17 };
        for (hour, direction) in [(8, "IN"), (end, "OUT")] {
            sqlx::query(
                "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 VALUES ($1, $2, $3, $4, 'MANUAL')",
            )
            .bind(tenant)
            .bind(id)
            .bind(local_instant(
                nov(day),
                NaiveTime::from_hms_opt(hour, 0, 0).unwrap(),
            ))
            .bind(direction)
            .execute(&mut **tx)
            .await
            .unwrap();
        }
    }
    id
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let first = employee(&mut tx, entity, "E1").await;
    let second = employee(&mut tx, entity, "E2").await;
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let calendar = Arc::new(leave::calendar::LeaveCalendar);
    let module = Payroll::new(db.app_user().clone(), clock, calendar, None);
    let time = module
        .attendance
        .clone()
        .with_payroll_locks(Arc::new(LockedMonths));
    attendance::shifts::create(
        &time,
        &caller(&owner),
        &meta(),
        &ShiftInput {
            code: "DAY".into(),
            name_ar: "وردية".into(),
            name_en: "Day shift".into(),
            start_time: "08:00".into(),
            end_time: "17:00".into(),
            grace_minutes: 15,
            work_days: vec![7, 1, 2, 3, 4],
            is_default: true,
            active: true,
        },
    )
    .await
    .unwrap();
    World {
        db,
        tenant,
        module,
        time,
        owner,
        hr,
        entity,
        first,
        second,
    }
}

/// An approved request for the 12th, as the decision job leaves it. The way through the approval is tested in
/// `attendance/tests/overtime_request_db.rs`.
async fn approved(w: &World, employee_id: Uuid, minutes: i32) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason) \
         VALUES ($1, $2, $3, $4, 'Synthetic stocktaking') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee_id)
    .bind(nov(12))
    .bind(minutes)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE time_overtime_requests SET status = 'APPROVED', decided_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    let days = FactDays {
        employee_id,
        from: nov(12),
        to: nov(12),
    };
    let calendar = leave::calendar::LeaveCalendar;
    let cause = SheetDifferenceCause::OvertimeRequest;
    sheet::fact_changed((&calendar, &LockedMonths), &mut tx, &[days], cause)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn taken_back(w: &World, id: Uuid) {
    let input = OvertimeRequestWithdrawInput {
        reason: REASON.into(),
    };
    overtime_request::withdraw(&w.time, &caller(&w.owner), &meta(), id, &input)
        .await
        .unwrap();
}

/// HR's answer on every open overtime row of `employee`: the offered minutes, or none. Returns the offers, oldest
/// day first.
async fn answer(w: &World, employee: Uuid, yes: bool) -> Vec<i64> {
    let owner = caller(&w.owner);
    let filter = ItemFilter {
        item_type: Some(SheetItemType::Overtime),
        employee_id: Some(employee),
        ..ItemFilter::default()
    };
    let page = PageRequest::new(Some(200), None).unwrap();
    let items: Vec<SheetItem> = sheet::items(&w.time, &owner, w.entity, MONTH, &filter, &page)
        .await
        .unwrap()
        .items;
    let offers: Vec<i64> = items
        .iter()
        .map(|item| item.overtime.unwrap().offered_minutes)
        .collect();
    let decisions = items
        .iter()
        .zip(&offers)
        .map(|(item, offered)| SheetDecisionInput {
            employee_id: employee,
            work_date: item.work_date,
            decision: if yes {
                SheetDecisionCode::Accepted
            } else {
                SheetDecisionCode::Refused
            },
            accepted_minutes: yes.then_some(*offered),
            reason: (!yes).then(|| REASON.to_owned()),
            facts_key: item.facts_key.clone(),
        })
        .collect();
    let input = SheetDecisionsInput { decisions };
    let saved = sheet::decide(&w.time, &owner, &meta(), w.entity, MONTH, &input)
        .await
        .unwrap();
    assert_eq!(saved.refused, 0, "{saved:?}");
    offers
}

async fn confirm(w: &World) {
    let owner = caller(&w.owner);
    let read = sheet::sheet(&w.time, &owner, w.entity, MONTH)
        .await
        .unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: false,
        left_out: false,
        reason: None,
    };
    sheet::confirm(&w.time, &owner, &meta(), w.entity, MONTH, &input)
        .await
        .unwrap();
}

async fn run_of(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    let run = create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
    calculate(w, run.id).await;
    run.id
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn send(w: &World, run: Uuid) -> Result<PayrollRun, AppError> {
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await
}

async fn pay(w: &World, run: Uuid) {
    send(w, run).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn payslip(w: &World, run: Uuid, employee: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, employee)
        .await
        .unwrap()
}

/// What the payslip pays in the lines of `code`, in halalas.
async fn paid(w: &World, run: Uuid, employee: Uuid, code: &str) -> i64 {
    let payslip = payslip(w, run, employee).await;
    let lines = payslip.lines.iter().filter(|line| line.code == code);
    lines.map(|line| line.amount).sum()
}

/// Overtime typed in the run: (entry id, its version).
async fn typed(w: &World, run: Uuid, employee: Uuid, minutes: i32) -> (Uuid, i32) {
    let input: RunEntryInput = serde_json::from_value(json!({
        "employee_id": employee, "kind": "OVERTIME", "overtime_minutes": minutes,
    }))
    .unwrap();
    let entry = payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap();
    (entry.id, entry.version)
}

async fn waiting(w: &World) -> Vec<SheetDifference> {
    let filter = DifferenceFilter {
        legal_entity_id: w.entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    sheet::differences(&w.time, &caller(&w.owner), &filter, &page)
        .await
        .unwrap()
        .items
}

fn says(error: &AppError, code: &str) -> bool {
    error.details.iter().any(|detail| detail.code == code)
}

#[tokio::test]
async fn an_hour_is_paid_once_from_request_sheet_and_entry() {
    let w = world().await;
    // One hour approved, two worked. The approval alone pays nothing.
    let request = approved(&w, w.first, 60).await;
    let run = run_of(&w, MONTH).await;
    assert_eq!(paid(&w, run, w.first, "OVERTIME").await, 0);

    assert_eq!(answer(&w, w.first, true).await, [60]);
    assert_eq!(answer(&w, w.second, false).await, [120]);
    confirm(&w).await;
    for _ in 0..2 {
        calculate(&w, run).await;
        assert_eq!(paid(&w, run, w.first, "OVERTIME").await, ONE_HOUR);
        assert_eq!(paid(&w, run, w.second, "OVERTIME").await, 0);
    }

    // The same hour typed as well: the run does not leave the house.
    let (entry, version) = typed(&w, run, w.first, 60).await;
    calculate(&w, run).await;
    let error = send(&w, run).await.unwrap_err();
    assert!(says(&error, "MAY_PAY_TWICE"), "{error:?}");
    assert!(says(&error, "OVERTIME_TWICE"), "{error:?}");
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), run, entry, version)
        .await
        .unwrap();
    calculate(&w, run).await;
    assert_eq!(paid(&w, run, w.first, "OVERTIME").await, ONE_HOUR);

    // The request is taken back while the month is open again: what was accepted with it is not paid.
    let reopen = SheetReopenInput {
        reason: REASON.into(),
    };
    sheet::reopen(
        &w.time,
        &caller(&w.owner),
        &meta(),
        w.entity,
        MONTH,
        &reopen,
    )
    .await
    .unwrap();
    taken_back(&w, request).await;
    calculate(&w, run).await;
    assert_eq!(paid(&w, run, w.first, "OVERTIME").await, 0);
    assert!(says(
        &send(&w, run).await.unwrap_err(),
        "ATTENDANCE_NOT_CONFIRMED"
    ));
    answer(&w, w.first, false).await;
    confirm(&w).await;
    calculate(&w, run).await;
    assert_eq!(paid(&w, run, w.first, "OVERTIME").await, 0);
    pay(&w, run).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_request_approved_after_the_salary_is_paid_once_in_the_next_one() {
    let w = world().await;
    // Without any request HR accepts the two hours of one and refuses those of the other.
    assert_eq!(answer(&w, w.first, true).await, [120]);
    answer(&w, w.second, false).await;
    confirm(&w).await;
    let november = run_of(&w, MONTH).await;
    assert_eq!(paid(&w, november, w.first, "OVERTIME").await, TWO_HOURS);
    pay(&w, november).await;

    // Paid already: an approval that comes later, and its withdrawal, move nothing.
    let of_first = approved(&w, w.first, 120).await;
    assert!(waiting(&w).await.is_empty());
    taken_back(&w, of_first).await;
    assert!(waiting(&w).await.is_empty());

    // Not paid: it waits for HR, who adds it to the next salary.
    let of_second = approved(&w, w.second, 120).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].employee.id, w.second);
    let add = SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: Some(120),
        reason: None,
        facts_key: found[0].facts_key.clone(),
        salary_month: None,
    };
    sheet::decide_difference(&w.time, &caller(&w.owner), &meta(), found[0].id, &add)
        .await
        .unwrap();
    let december = run_of(&w, "2026-12").await;
    for _ in 0..2 {
        calculate(&w, december).await;
        assert_eq!(paid(&w, december, w.second, DIFFERENCE).await, TWO_HOURS);
        assert_eq!(paid(&w, december, w.second, "OVERTIME").await, 0);
        assert_eq!(paid(&w, december, w.first, DIFFERENCE).await, 0);
    }
    // HR types the same hours in December: it is noticed.
    let (entry, version) = typed(&w, december, w.second, 120).await;
    calculate(&w, december).await;
    let twice = payslip(&w, december, w.second).await;
    assert!(twice.warnings.iter().any(|code| code == "OVERTIME_TWICE"));

    // Taken back, asked for and approved again: the day pays what was settled, so nothing is added.
    taken_back(&w, of_second).await;
    assert_eq!(waiting(&w).await.len(), 1);
    approved(&w, w.second, 120).await;
    assert!(waiting(&w).await.is_empty());
    calculate(&w, december).await;
    assert_eq!(paid(&w, december, w.second, DIFFERENCE).await, TWO_HOURS);

    // q987-1: his pay group does not show him the payslip, so the notice of the difference sends him to HR.
    let who = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.second, who.membership_id)
        .await
        .unwrap();
    sqlx::query("UPDATE payroll_pay_groups SET payslip_sharing = false WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    // December has no confirmed sheet: it is paid from live attendance here.
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), december, entry, version)
        .await
        .unwrap();
    calculate(&w, december).await;
    pay(&w, december).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let told: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT params->>'state' FROM notifications \
         WHERE recipient_membership_id = $1 AND kind = 'ATTENDANCE_DIFFERENCE_ADDED'",
    )
    .bind(who.membership_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(told, [Some("ASK_HR".to_owned())]);
    w.db.drop_database().await;
}

/// T-0286, q1085-4: a later difference is priced as the run of its month priced an hour, by 24 days, also when the company is back at
/// 30 days: two hours are 2 x (6 000 / 24 / 8 + 5 000 / 24 / 8 / 2) = 88.54. His payslip of November says both divisors.
#[tokio::test]
async fn a_later_difference_keeps_the_day_basis_of_its_month() {
    const BY_24_DAYS: i64 = 8_854;
    let w = world().await;
    let basis = async |value: &str| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query(
            "INSERT INTO payroll_calculation_settings (tenant_id, day_basis) VALUES ($1, $2) \
             ON CONFLICT ON CONSTRAINT payroll_calculation_settings_scope DO UPDATE SET day_basis = EXCLUDED.day_basis",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(value)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    };
    basis("DAYS_24").await;
    answer(&w, w.first, true).await;
    answer(&w, w.second, false).await;
    confirm(&w).await;
    let november = run_of(&w, MONTH).await;
    assert_eq!(paid(&w, november, w.first, "OVERTIME").await, BY_24_DAYS);
    let days = payslip(&w, november, w.first).await.work_days;
    assert_eq!((days.day_divisor, days.day_divisor_added), (30, 24));
    pay(&w, november).await;

    basis("DAYS_30").await;
    approved(&w, w.second, 120).await;
    let found = waiting(&w).await;
    let add = SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: Some(120),
        reason: None,
        facts_key: found[0].facts_key.clone(),
        salary_month: None,
    };
    sheet::decide_difference(&w.time, &caller(&w.owner), &meta(), found[0].id, &add)
        .await
        .unwrap();
    let december = run_of(&w, "2026-12").await;
    assert_eq!(paid(&w, december, w.second, DIFFERENCE).await, BY_24_DAYS);
    let days = payslip(&w, december, w.second).await.work_days;
    assert_eq!((days.day_divisor, days.day_divisor_added), (30, 30));
    w.db.drop_database().await;
}

/// HR is the manager of `employee`, so that the request of the account owner has somebody to answer it. HR's own
/// record stands in another legal entity: it is in no run here.
async fn hr_manages(w: &World, employee: Uuid) {
    let tenant = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let elsewhere: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Synthetic two') RETURNING id",
    )
    .bind(tenant)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let manager = self::employee(&mut tx, elsewhere, "HRE").await;
    people::directory::seed_user_link(&mut tx, manager, w.hr.membership_id)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(tenant)
        .bind(manager)
        .bind(employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// A request the whole way: sent for `employee`, approved by his manager, applied by the worker.
async fn asked_and_approved(w: &World, employee: Uuid, day: u32, minutes: i64) -> Option<i64> {
    let owner = caller(&w.owner);
    let input = OvertimeRequestInput {
        employee_id: Some(employee),
        work_date: CivilDate::from_naive(nov(day)),
        minutes,
        reason: "Synthetic stocktaking".into(),
    };
    let asked = overtime_request::submit(&w.time, &owner, &meta(), &input)
        .await
        .unwrap();
    let engine = &w.time.approvals;
    let approval = asked.approval_request_id.unwrap();
    let seen = approvals::requests::get(engine, &owner, approval)
        .await
        .unwrap();
    let decision = DecisionInput {
        decision: Decision::Approve,
        activation: seen.request.activation,
        comment: None,
    };
    approvals::requests::decide(engine, &caller(&w.hr), &meta(), approval, &decision)
        .await
        .unwrap();
    let mut registry = JobRegistry::new();
    let job = || attendance::decision::DECISION_JOB;
    let handler = attendance::decision::DecisionHandler {
        calendar: w.time.calendar.clone(),
    };
    registry
        .register_job(job(), handler, jobs::JobOptions::default())
        .unwrap();
    registry
        .subscribe(approvals::REQUEST_APPROVED, job(), Retry::UpTo(3))
        .unwrap();
    let config = WorkerConfig::new("overtime-pay-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    while worker.run_once().await.unwrap() > 0 {}
    let applied = overtime_request::get(&w.time, &owner, asked.id)
        .await
        .unwrap();
    assert_eq!(applied.status, OvertimeRequestStatus::Approved);
    applied.worked_minutes
}

/// Labour Law Art. 107(3), R-OT-04: on a rest day and on a holiday every worked minute is overtime, not only those
/// after the shift. The hour itself costs the same as on a work day, on top of the monthly wage.
#[tokio::test]
async fn a_rest_day_and_a_holiday_go_from_the_request_to_the_salary() {
    let w = world().await;
    hr_manages(&w, w.first).await;
    // Both came for three hours on Fri 13, and Wed 18, on which they worked 08:00-17:00, is a holiday.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for employee in [w.first, w.second] {
        for (hour, direction) in [(9, "IN"), (12, "OUT")] {
            let at = local_instant(nov(13), NaiveTime::from_hms_opt(hour, 0, 0).unwrap());
            sqlx::query(
                "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 VALUES ($1, $2, $3, $4, 'MANUAL')",
            )
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(employee)
            .bind(at)
            .bind(direction)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
    }
    sqlx::query(
        "INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en) \
         VALUES ($1, $2, 'SYNTHETIC_DAY', 'عطلة تجريبية', 'Synthetic holiday')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(nov(18))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // The approver reads every worked minute, not only what came after 17:00.
    assert_eq!(
        asked_and_approved(&w, w.first, 13, 120).await,
        Some(180),
        "the rest day"
    );
    assert_eq!(
        asked_and_approved(&w, w.first, 18, 600).await,
        Some(540),
        "the holiday"
    );
    // The 12th without a request: all of it. Two hours of three on the rest day, the nine worked on the holiday.
    assert_eq!(answer(&w, w.first, true).await, [120, 120, 540]);
    assert_eq!(answer(&w, w.second, false).await, [120, 180, 540]);
    confirm(&w).await;

    let run = run_of(&w, MONTH).await;
    for _ in 0..2 {
        calculate(&w, run).await;
        // 13 hours at 25.00 + half of 20.83, rounded once.
        assert_eq!(paid(&w, run, w.first, "OVERTIME").await, 46_042);
        assert_eq!(paid(&w, run, w.second, "OVERTIME").await, 0);
    }
    // The wage of the month pays the holiday already, so the overtime is the only difference between the two.
    let (with, without) = (
        payslip(&w, run, w.first).await,
        payslip(&w, run, w.second).await,
    );
    assert_eq!(
        with.gross_amount.halalas() - without.gross_amount.halalas(),
        46_042
    );
    pay(&w, run).await;
    assert_eq!(paid(&w, run, w.first, "OVERTIME").await, 46_042);
    w.db.drop_database().await;
}

/// T-0280 S1: what a request will do follows the attendance source of the employee's pay group, not only the company's.
#[tokio::test]
async fn the_preview_of_a_request_follows_the_source_of_his_pay_group() {
    use attendance::overtime_request::{OvertimePreviewQuery, OvertimeRequestEffect, preview};
    use tenancy::settings::SheetAttendanceSource as Source;
    let w = world().await;
    let owner = caller(&w.owner);
    let query = OvertimePreviewQuery {
        employee_id: Some(w.first),
        work_date: CivilDate::from_naive(nov(12)),
        minutes: Some(60),
    };
    let sheet = preview(&w.time, &owner, &query).await.unwrap().effect;
    assert_eq!(sheet, OvertimeRequestEffect::Sheet);
    let groups = payroll::pay_groups::list(&w.module, &owner, None)
        .await
        .unwrap();
    for (version, source, effect) in [
        (1, Some(Source::Live), OvertimeRequestEffect::EnteredByHand),
        (2, None, OvertimeRequestEffect::Sheet),
    ] {
        let input = payroll::pay_group_settings::PayGroupSettingsInput {
            pay_day: None,
            cutoff_day: None,
            attendance_source: source,
            payslip_sharing: payroll::pay_group_settings::PayslipSharing {
                enabled: true,
                share_after_days: None,
                email: true,
            },
            expected_version: version,
        };
        let group = groups.items[0].id;
        payroll::pay_group_settings::set(&w.module, &owner, &meta(), group, &input)
            .await
            .unwrap();
        let found = preview(&w.time, &owner, &query).await.unwrap().effect;
        assert_eq!(found, effect);
    }
    w.db.drop_database().await;
}
