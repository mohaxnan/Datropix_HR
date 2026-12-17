//! T-0207 slice 2 against a real PostgreSQL (TestDb): an overtime hour is paid once, whatever of request, sheet
//! and entry by hand speaks of it, also after a recalculation, after the request was taken back, and in the
//! salary after the one that was locked. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use attendance::Attendance;
use attendance::compute::local_instant;
use attendance::overtime_request::{self, OvertimeRequestWithdrawInput};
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
use kernel::{AppError, FakeClock, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::payslips::Payslip;
use payroll::runs::{PayrollRun, PayrollRunInput, RunEntryInput};
use payroll::time_locks::LockedMonths;
use serde_json::json;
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
    sheet::fact_changed(&calendar, &mut tx, &[days], cause)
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

/// HR's answer on the overtime of the 12th: the offered minutes, or none.
async fn answer(w: &World, employee: Uuid, yes: bool) -> i64 {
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
    assert_eq!(items.len(), 1, "{items:?}");
    let offered = items[0].overtime.unwrap().offered_minutes;
    let decisions = vec![SheetDecisionInput {
        employee_id: employee,
        work_date: items[0].work_date,
        decision: if yes {
            SheetDecisionCode::Accepted
        } else {
            SheetDecisionCode::Refused
        },
        accepted_minutes: yes.then_some(offered),
        reason: (!yes).then(|| REASON.to_owned()),
        facts_key: items[0].facts_key.clone(),
    }];
    let input = SheetDecisionsInput { decisions };
    sheet::decide(&w.time, &owner, &meta(), w.entity, MONTH, &input)
        .await
        .unwrap();
    offered
}

async fn confirm(w: &World) {
    let owner = caller(&w.owner);
    let read = sheet::sheet(&w.time, &owner, w.entity, MONTH)
        .await
        .unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: false,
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
    let run = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &input)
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

/// Overtime typed in the run.
async fn typed(w: &World, run: Uuid, employee: Uuid, minutes: i32) -> Uuid {
    let input: RunEntryInput = serde_json::from_value(json!({
        "employee_id": employee, "kind": "OVERTIME", "overtime_minutes": minutes,
    }))
    .unwrap();
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap()
        .id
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

    assert_eq!(answer(&w, w.first, true).await, 60);
    assert_eq!(answer(&w, w.second, false).await, 120);
    confirm(&w).await;
    for _ in 0..2 {
        calculate(&w, run).await;
        assert_eq!(paid(&w, run, w.first, "OVERTIME").await, ONE_HOUR);
        assert_eq!(paid(&w, run, w.second, "OVERTIME").await, 0);
    }

    // The same hour typed as well: the run does not leave the house.
    let entry = typed(&w, run, w.first, 60).await;
    calculate(&w, run).await;
    let error = send(&w, run).await.unwrap_err();
    assert!(says(&error, "MAY_PAY_TWICE"), "{error:?}");
    assert!(says(&error, "OVERTIME_TWICE"), "{error:?}");
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), run, entry)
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
    assert_eq!(answer(&w, w.first, true).await, 120);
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
    typed(&w, december, w.second, 120).await;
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
    w.db.drop_database().await;
}
