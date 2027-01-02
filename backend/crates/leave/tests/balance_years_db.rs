//! T-0252 S3 against a real PostgreSQL (TestDb): the leave year of a balance (the company's by the hire date, the
//! calendar or a chosen day, or the employee's own), the year-end rule (carry up to N days, carry all, reset), the
//! daily job that writes each year end once, written year ends that stand after the settings change, the guards of
//! the own-year action and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
    Registry, RoleAccess,
};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, TenantContext};
use leave::Leave;
use leave::balances::LeaveBalance;
use leave::decision::Applied;
use leave::law::{self, Accrual, BalanceYear, RateSchedule};
use leave::requests::{LeaveRequestInput, LeaveStatus};
use leave::years::{EmployeeBalanceYearInput, LeaveYearEndCorrectionInput, LeaveYearEndRule};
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

/// The default roles without `leave.paper.open`: outside the circle of a private type (T-0247).
struct WithoutPaper;

impl AccessControl for WithoutPaper {
    fn grants<'a>(
        &'a self,
        tx: &'a mut db::TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        if permission == leave::PAPER_OPEN {
            return Box::pin(async { Ok(Grants::none()) });
        }
        ACCESS.grants(tx, principal, permission)
    }
}

static WITHOUT_PAPER: WithoutPaper = WithoutPaper;

struct World {
    db: TestDb,
    tenant: TenantContext,
    leave: Leave,
    hr: Principal,
    staff: Principal,
    /// Hired 2024-03-01.
    joiner: Uuid,
    /// Hired 2019-01-01, linked to `staff`.
    staff_employee: Uuid,
    /// Hired 2020-01-01, linked to nobody until a test links `hr` to him.
    other_employee: Uuid,
}

/// The clock's day: 2026-12-11 (Riyadh).
fn today() -> NaiveDate {
    day(2026, 12, 11)
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn hire() -> NaiveDate {
    day(2024, 3, 1)
}

/// The days the annual type (21 a year, 30 from the fifth year) earns from the joiner's hire date to `until`
/// (exclusive).
fn accrued(until: NaiveDate) -> i64 {
    law::accrued_x100(hire(), until, 21, 30, 5)
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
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
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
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
    let mut ids = Vec::new();
    for (code, hired) in [
        ("JOINER", "2024-03-01"),
        ("STAFF", "2019-01-01"),
        ("OTHER", "2020-01-01"),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3::date, $4) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hired)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    people::directory::seed_user_link(&mut tx, ids[1], staff.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        leave: Leave::new(db.app_user().clone(), clock)
            .with_settlements(Arc::new(leave::demo::NoSettlements)),
        db,
        tenant,
        hr,
        staff,
        joiner: ids[0],
        staff_employee: ids[1],
        other_employee: ids[2],
    }
}

async fn set(w: &World, key: &str, value_type: &str, value: Value) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(key)
    .bind(value_type)
    .bind(value)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn annual(w: &World, employee: Uuid, as_of: NaiveDate) -> LeaveBalance {
    leave::balances::get(
        &w.leave,
        &caller(&w.hr),
        employee,
        Some(CivilDate::from_naive(as_of)),
    )
    .await
    .unwrap()
    .items
    .into_iter()
    .find(|one| one.leave_type_code == "annual")
    .unwrap()
}

async fn record(w: &World, on: NaiveDate) -> usize {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    // The company's leave types exist (any leave read seeds them; the job itself never does).
    leave::ensure_setup(&mut tx).await.unwrap();
    let written = leave::years::record_year_ends(&mut tx, on, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    written
}

#[tokio::test]
async fn calendar_years_carry_up_to_the_cap_and_the_job_writes_each_year_end_once() {
    let w = world().await;
    set(&w, "leave.balance_year", "string", json!("CALENDAR")).await;
    set(&w, "leave.annual_carry_over_max_days", "integer", json!(5)).await;

    // Hired 2024-03-01, no leave: at 2025-01-01 he holds what he earned and keeps 5 days; at 2026-01-01 the 5 days
    // plus a full year of 21, and keeps 5 again.
    let (first, second) = (day(2025, 1, 1), day(2026, 1, 1));
    let held_first = accrued(first);
    let held_second = 500 + accrued(second) - accrued(first);
    let lapsed = (held_first - 500) + (held_second - 500);
    let balance = annual(&w, w.joiner, today()).await;
    assert_eq!(balance.forfeited_x100, lapsed);
    assert_eq!(balance.available_x100, accrued(today()) - lapsed);
    let not_counted = balance.not_counted.unwrap();
    assert_eq!(not_counted.carry_over_max_days, 5);
    assert_eq!(not_counted.days_x100, lapsed);

    // The job writes the two year ends, once.
    assert!(record(&w, today()).await >= 2);
    assert_eq!(record(&w, today()).await, 0);
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    assert_eq!(view.company, BalanceYear::Calendar);
    assert_eq!(view.own, None);
    assert_eq!(view.year_start, CivilDate::from_naive(second));
    assert_eq!(
        view.next_year_start,
        CivilDate::from_ymd(2027, 1, 1).unwrap()
    );
    let lines: Vec<_> = view
        .lines
        .iter()
        .filter(|line| line.leave_type_code == "annual")
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].year_end, CivilDate::from_naive(second));
    assert_eq!(lines[0].held_x100, held_second);
    assert_eq!(lines[0].kept_x100, 500);
    assert_eq!(lines[0].lapsed_x100, held_second - 500);
    assert_eq!(lines[0].rule, LeaveYearEndRule::CarryUpTo);
    assert_eq!(lines[0].cap_days, Some(5));
    assert_eq!(lines[1].year_end, CivilDate::from_naive(first));
    assert_eq!(lines[1].lapsed_x100, held_first - 500);

    // A later reset never rewrites a written year end: the balance today is the same. The year end not written yet
    // (2027-01-01) follows today's rule: nothing is kept.
    set(&w, "leave.annual_year_end", "string", json!("RESET")).await;
    assert_eq!(annual(&w, w.joiner, today()).await.forfeited_x100, lapsed);
    let at_next = annual(&w, w.joiner, day(2027, 1, 1)).await;
    assert_eq!(at_next.available_x100, 0);
    assert_eq!(at_next.not_counted.unwrap().carry_over_max_days, 0);
}

#[tokio::test]
async fn joining_date_years_carry_all_or_reset_and_an_employee_may_have_his_own_year() {
    let w = world().await;
    let meta = RequestMeta::default();
    // Joining date (the default) and carry all: nothing lapses.
    set(&w, "leave.annual_year_end", "string", json!("CARRY_ALL")).await;
    let balance = annual(&w, w.joiner, today()).await;
    assert_eq!(balance.forfeited_x100, 0);
    assert_eq!(balance.not_counted, None);
    assert_eq!(balance.available_x100, accrued(today()));

    // Reset: everything held at the anniversaries 2025-03-01 and 2026-03-01 lapses.
    set(&w, "leave.annual_year_end", "string", json!("RESET")).await;
    let balance = annual(&w, w.joiner, today()).await;
    assert_eq!(balance.forfeited_x100, accrued(day(2026, 3, 1)));
    assert_eq!(
        balance.available_x100,
        accrued(today()) - accrued(day(2026, 3, 1))
    );

    // His own year from 1 July, with up to 5 days carried: the year ends are 2024-07-01, 2025-07-01, 2026-07-01.
    set(&w, "leave.annual_year_end", "string", json!("CARRY_UP_TO")).await;
    set(&w, "leave.annual_carry_over_max_days", "integer", json!(5)).await;
    let own = BalanceYear::custom(7, 1).unwrap();
    let view = leave::years::set_own(
        &w.leave,
        &caller(&w.hr),
        &meta,
        w.joiner,
        &EmployeeBalanceYearInput { own: Some(own) },
    )
    .await
    .unwrap();
    assert_eq!(view.own, Some(own));
    assert_eq!(view.company, BalanceYear::JoiningDate);
    assert_eq!(view.year_start, CivilDate::from_ymd(2026, 7, 1).unwrap());
    assert_eq!(
        view.next_year_start,
        CivilDate::from_ymd(2027, 7, 1).unwrap()
    );
    let schedule = RateSchedule::of_entitlements(
        hire(),
        Accrual {
            per_year: 21,
            per_year_after: 30,
            threshold_years: 5,
        },
        &[],
    );
    let expected: i64 = law::year_ends(
        &law::YearEndInput {
            hire_date: hire(),
            until: today(),
            schedule: &schedule,
            year: own,
            cap_x100: 500,
            opening_x100: 0,
            approved: &[],
        },
        &BTreeMap::new(),
    )
    .iter()
    .map(|end| end.lapsed_x100)
    .sum();
    assert!(expected > 0);
    let balance = annual(&w, w.joiner, today()).await;
    assert_eq!(balance.forfeited_x100, expected);
    // Kept 5 days at 2026-07-01, plus what he earned since.
    assert_eq!(
        balance.available_x100,
        500 + accrued(today()) - accrued(day(2026, 7, 1))
    );

    // Back to the company's year.
    let view = leave::years::set_own(
        &w.leave,
        &caller(&w.hr),
        &meta,
        w.joiner,
        &EmployeeBalanceYearInput { own: None },
    )
    .await
    .unwrap();
    assert_eq!(view.own, None);
    assert_eq!(view.year_start, CivilDate::from_ymd(2026, 3, 1).unwrap());

    // 29 February is not in every year; an employee without the right cannot set one; nobody sets his own.
    let error = leave::years::set_own(
        &w.leave,
        &caller(&w.hr),
        &meta,
        w.joiner,
        &EmployeeBalanceYearInput {
            own: Some(BalanceYear::Custom { month: 2, day: 29 }),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("own".into(), "INVALID_VALUE".into())]
    );
    let refused = leave::years::set_own(
        &w.leave,
        &caller(&w.staff),
        &meta,
        w.staff_employee,
        &EmployeeBalanceYearInput {
            own: Some(BalanceYear::Calendar),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.other_employee, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = leave::years::set_own(
        &w.leave,
        &caller(&w.hr),
        &meta,
        w.other_employee,
        &EmployeeBalanceYearInput {
            own: Some(BalanceYear::Calendar),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("employee_id".into(), "OWN_BALANCE_YEAR".into())]
    );
}

#[tokio::test]
async fn leave_years_stay_inside_their_company() {
    let w = world().await;
    let meta = RequestMeta::default();
    leave::years::set_own(
        &w.leave,
        &caller(&w.hr),
        &meta,
        w.joiner,
        &EmployeeBalanceYearInput {
            own: Some(BalanceYear::Calendar),
        },
    )
    .await
    .unwrap();
    record(&w, today()).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let error = leave::years::of_employee(&w.leave, &caller(&other_hr), w.joiner)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = leave::years::set_own(
        &w.leave,
        &caller(&other_hr),
        &meta,
        w.joiner,
        &EmployeeBalanceYearInput { own: None },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // Their job writes nothing for our employees, and our rows are not theirs.
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    assert_eq!(
        leave::years::record_year_ends(&mut tx, today(), None)
            .await
            .unwrap(),
        0
    );
    let seen: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM leave_employee_balance_years) + (SELECT count(*) FROM leave_year_end_lines)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(seen, 0);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn the_day_count_gives_the_balance_the_request_is_checked_against() {
    let w = world().await;
    let (start, end) = (day(2026, 12, 20), day(2026, 12, 24));
    let count = |employee: Option<Uuid>, code: &'static str| {
        let leave = w.leave.clone();
        let hr = w.hr;
        async move {
            leave::requests::day_count_for(
                &leave,
                &caller(&hr),
                code,
                CivilDate::from_naive(start),
                CivilDate::from_naive(end),
                None,
                employee,
            )
            .await
            .unwrap()
        }
    };
    // ACCRUED (the default): earned by the last day, as the balance on that day (no year end between).
    let accrued_by_end = annual(&w, w.joiner, end).await.available_x100;
    let result = count(Some(w.joiner), "annual").await;
    assert_eq!(result.available_x100, Some(accrued_by_end));
    assert_eq!(
        result.availability,
        Some(leave::requests::LeaveAvailability::Accrued)
    );
    // FULL_YEAR: the whole leave year of the last day (joining date: up to 2027-03-01).
    set(
        &w,
        "leave.annual_availability",
        "string",
        json!("FULL_YEAR"),
    )
    .await;
    let result = count(Some(w.joiner), "annual").await;
    assert_eq!(
        result.available_x100,
        Some(accrued_by_end + accrued(day(2027, 3, 1)) - accrued(end))
    );
    assert_eq!(
        result.availability,
        Some(leave::requests::LeaveAvailability::FullYear)
    );
    // No balance for a type with tiers, nor without an employee (HR is linked to none).
    assert_eq!(count(Some(w.joiner), "sick").await.available_x100, None);
    let own = count(None, "annual").await;
    assert_eq!((own.available_x100, own.availability), (None, None));
    // Another company's employee is not found.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let error = leave::requests::day_count_for(
        &w.leave,
        &caller(&other_hr),
        "annual",
        CivilDate::from_naive(start),
        CivilDate::from_naive(end),
        None,
        Some(w.joiner),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_year_end_waits_for_a_pending_request_and_private_lines_stay_in_their_circle() {
    let w = world().await;
    set(&w, "leave.balance_year", "string", json!("CALENDAR")).await;
    set(&w, "leave.annual_carry_over_max_days", "integer", json!(5)).await;
    // A request over the 2027-01-01 year end, still PENDING when the job runs on 2027-01-02.
    leave::requests::submit(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        &LeaveRequestInput {
            day_part: None,
            outside_window_reason: None,
            employee_id: Some(w.joiner),
            leave_type_code: "annual".into(),
            start_date: CivilDate::from_ymd(2026, 12, 28).unwrap(),
            end_date: CivilDate::from_ymd(2027, 1, 5).unwrap(),
            note: None,
            paper_file_ids: Vec::new(),
            event_date: None,
        },
    )
    .await
    .unwrap();
    record(&w, day(2027, 1, 2)).await;
    let annual_lines = |view: &leave::years::EmployeeBalanceYear| {
        view.lines
            .iter()
            .filter(|line| line.leave_type_code == "annual")
            .map(|line| line.year_end)
            .collect::<Vec<_>>()
    };
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    // 2025-01-01 and 2026-01-01 are written; 2027-01-01 waits for the decision.
    assert_eq!(
        annual_lines(&view),
        [
            CivilDate::from_ymd(2026, 1, 1).unwrap(),
            CivilDate::from_ymd(2025, 1, 1).unwrap()
        ]
    );

    // 60 days after the year end the line no longer waits (q669-8).
    record(&w, day(2027, 3, 10)).await;
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    assert_eq!(annual_lines(&view).len(), 3);

    // With annual made private, a reader without `leave.paper.open` sees none of its lines.
    let admin = w.db.admin_pool().await;
    sqlx::query("UPDATE leave_types SET private = true WHERE tenant_id = $1 AND code = 'annual'")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&admin)
        .await
        .unwrap();
    let outside = Caller {
        principal: w.hr,
        access: &WITHOUT_PAPER,
    };
    let view = leave::years::of_employee(&w.leave, &outside, w.joiner)
        .await
        .unwrap();
    assert!(annual_lines(&view).is_empty());
    let hidden_start = view.year_start;
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    assert_eq!(annual_lines(&view).len(), 3);
    // The year is cut by every line, the hidden ones too (q669-9).
    assert_eq!(view.year_start, hidden_start);
}

fn correction(year_end: NaiveDate, lapsed_x100: i64, reason: &str) -> LeaveYearEndCorrectionInput {
    LeaveYearEndCorrectionInput {
        leave_type_code: "annual".into(),
        year_end: CivilDate::from_naive(year_end),
        lapsed_x100,
        reason: reason.into(),
    }
}

#[tokio::test]
async fn hr_corrects_a_written_year_end_with_a_new_line_and_the_newest_stands() {
    let w = world().await;
    let meta = RequestMeta::default();
    set(&w, "leave.balance_year", "string", json!("CALENDAR")).await;
    set(&w, "leave.annual_carry_over_max_days", "integer", json!(5)).await;
    record(&w, today()).await;
    let first = day(2025, 1, 1);
    let before = annual(&w, w.joiner, today()).await;
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    let line = view
        .lines
        .iter()
        .find(|line| {
            line.leave_type_code == "annual" && line.year_end == CivilDate::from_naive(first)
        })
        .unwrap()
        .clone();
    assert!(line.lapsed_x100 > 0);
    assert!(line.corrections.is_empty());

    // Nothing lapses at 2025-01-01 after all: the balance gets those days back; the line stays as written.
    let hr = caller(&w.hr);
    let view = leave::years::correct(
        &w.leave,
        &hr,
        &meta,
        w.joiner,
        &correction(first, 0, "Approved carry-over"),
    )
    .await
    .unwrap();
    let corrected = view
        .lines
        .iter()
        .find(|one| one.leave_type_code == "annual" && one.year_end == CivilDate::from_naive(first))
        .unwrap();
    assert_eq!(corrected.lapsed_x100, line.lapsed_x100);
    assert_eq!(corrected.corrections.len(), 1);
    assert_eq!(corrected.corrections[0].lapsed_x100, 0);
    assert_eq!(corrected.corrections[0].kept_x100, line.held_x100);
    assert_eq!(
        corrected.corrections[0].corrected_by_membership_id,
        Some(w.hr.membership_id)
    );
    assert_eq!(corrected.corrections[0].leave_request_id, None);
    let after = annual(&w, w.joiner, today()).await;
    assert_eq!(
        after.forfeited_x100,
        before.forfeited_x100 - line.lapsed_x100
    );
    assert_eq!(
        after.available_x100,
        before.available_x100 + line.lapsed_x100
    );

    // A second correction: the newest stands, both stay.
    let view = leave::years::correct(
        &w.leave,
        &hr,
        &meta,
        w.joiner,
        &correction(first, 100, "One day lapses"),
    )
    .await
    .unwrap();
    let corrected = view
        .lines
        .iter()
        .find(|one| one.leave_type_code == "annual" && one.year_end == CivilDate::from_naive(first))
        .unwrap();
    assert_eq!(corrected.corrections.len(), 2);
    assert_eq!(corrected.corrections[0].lapsed_x100, 100);
    assert_eq!(
        annual(&w, w.joiner, today()).await.forfeited_x100,
        before.forfeited_x100 - line.lapsed_x100 + 100
    );

    // Refusals: no such line, more than it held, a too short reason, one's own.
    let codes = |error: AppError| field_codes(&error);
    let error = leave::years::correct(
        &w.leave,
        &hr,
        &meta,
        w.joiner,
        &correction(day(2025, 3, 1), 0, "No line"),
    )
    .await
    .unwrap_err();
    assert_eq!(codes(error), [("year_end".into(), "NOT_FOUND".into())]);
    let error = leave::years::correct(
        &w.leave,
        &hr,
        &meta,
        w.joiner,
        &correction(first, line.held_x100 + 1, "Too many"),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(error),
        [("lapsed_x100".into(), "OUT_OF_RANGE".into())]
    );
    let error = leave::years::correct(
        &w.leave,
        &hr,
        &meta,
        w.joiner,
        &correction(first, 0, "  x "),
    )
    .await
    .unwrap_err();
    assert_eq!(codes(error), [("reason".into(), "INVALID_VALUE".into())]);
    let refused = leave::years::correct(
        &w.leave,
        &caller(&w.staff),
        &meta,
        w.staff_employee,
        &correction(first, 0, "Mine"),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.other_employee, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = leave::years::correct(
        &w.leave,
        &hr,
        &meta,
        w.other_employee,
        &correction(first, 0, "Mine"),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(error),
        [("employee_id".into(), "OWN_BALANCE_YEAR".into())]
    );
}

#[tokio::test]
async fn the_job_writes_from_its_first_day_and_a_leave_setting_registers_it() {
    let w = world().await;
    set(&w, "leave.balance_year", "string", json!("CALENDAR")).await;
    // From 2026-01-01 on: the 2025-01-01 year end stays live, 2026-01-01 is written.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    leave::years::record_year_ends(&mut tx, today(), Some(day(2026, 1, 1)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    let written: Vec<_> = view
        .lines
        .iter()
        .filter(|line| line.leave_type_code == "annual")
        .map(|line| line.year_end)
        .collect();
    assert_eq!(written, [CivilDate::from_ymd(2026, 1, 1).unwrap()]);

    // Another key: nothing registered; a leave key: the daily schedule, with the day it starts writing.
    let schedules = || async {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let rows: Vec<Value> = sqlx::query_scalar(
            "SELECT payload FROM job_schedules WHERE tenant_id = $1 AND name = 'leave.year_end'",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows
    };
    leave::years::settings_changed(&w.leave, &w.tenant, ["general.timezone"]).await;
    assert!(schedules().await.is_empty());
    leave::years::settings_changed(&w.leave, &w.tenant, ["leave.annual_year_end"]).await;
    let rows = schedules().await;
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0]["from"]
            .as_str()
            .unwrap()
            .parse::<NaiveDate>()
            .is_ok()
    );
}

/// q681-1: the request pending over the 2027-01-01 year end, approved after the 60-day limit wrote the line.
async fn stale_line_with_a_pending_request(w: &World) -> leave::requests::LeaveRequest {
    set(w, "leave.balance_year", "string", json!("CALENDAR")).await;
    set(w, "leave.annual_carry_over_max_days", "integer", json!(5)).await;
    let request = leave::requests::submit(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        &LeaveRequestInput {
            day_part: None,
            outside_window_reason: None,
            employee_id: Some(w.joiner),
            leave_type_code: "annual".into(),
            start_date: CivilDate::from_ymd(2026, 12, 28).unwrap(),
            end_date: CivilDate::from_ymd(2027, 1, 5).unwrap(),
            note: None,
            paper_file_ids: Vec::new(),
            event_date: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(request.status, LeaveStatus::Pending);
    // 60 days after the year end the line is written without the pending request (q669-8).
    record(w, day(2027, 3, 10)).await;
    request
}

/// The decision job's work for `request`, as the worker role in one transaction.
async fn approve(w: &World, request: &leave::requests::LeaveRequest) -> Applied {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let applied = leave::decision::apply_in(
        &attendance::NoPayrollLocks,
        &mut tx,
        request.approval_request_id.unwrap(),
        request.id,
        LeaveStatus::Approved,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    applied
}

fn annual_line(
    view: &leave::years::EmployeeBalanceYear,
    year_end: NaiveDate,
) -> leave::years::LeaveYearEndLine {
    view.lines
        .iter()
        .find(|line| {
            line.leave_type_code == "annual" && line.year_end == CivilDate::from_naive(year_end)
        })
        .unwrap()
        .clone()
}

#[tokio::test]
async fn a_late_approval_corrects_the_written_year_end_so_the_days_are_never_lost_twice() {
    let w = world().await;
    let request = stale_line_with_a_pending_request(&w).await;
    let year_end = day(2027, 1, 1);
    let as_of = day(2027, 3, 10);
    let days = i64::from(request.days) * 100;
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    let line = annual_line(&view, year_end);
    // The line was written without the request: everything above the 5 days lapsed, and it is flagged for HR.
    assert_eq!(line.kept_x100, 500);
    assert!(
        line.lapsed_x100 >= days,
        "the scenario needs a lapse of at least the request's days"
    );
    assert!(line.pending_request_before);
    assert!(!annual_line(&view, day(2026, 1, 1)).pending_request_before);
    let before = annual(&w, w.joiner, as_of).await;
    assert_eq!(before.pending_x100, days);

    // Approved now: the request counts in 2026, so the year end lapses `days` less (as if approved in time). Without
    // the correction the days would be taken as leave AND lapse (the double loss).
    assert_eq!(
        approve(&w, &request).await,
        Applied::Decided(LeaveStatus::Approved)
    );
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    let corrected = annual_line(&view, year_end);
    assert_eq!(
        corrected.lapsed_x100, line.lapsed_x100,
        "the line never changes"
    );
    assert!(!corrected.pending_request_before);
    assert_eq!(corrected.corrections.len(), 1);
    let automatic = &corrected.corrections[0];
    assert_eq!(automatic.lapsed_x100, line.lapsed_x100 - days);
    assert_eq!(automatic.leave_request_id, Some(request.id));
    assert_eq!(automatic.corrected_by_membership_id, None);
    // An earlier year end is not touched.
    assert!(annual_line(&view, day(2026, 1, 1)).corrections.is_empty());
    let after = annual(&w, w.joiner, as_of).await;
    assert_eq!(after.used_x100, days);
    assert_eq!(after.pending_x100, 0);
    assert_eq!(after.forfeited_x100, before.forfeited_x100 - days);
    // What he holds is what he held with the request still open (or refused): 5 days carried plus 2027's accrual; the
    // leave came out of what would have lapsed.
    assert_eq!(after.available_x100, before.available_x100 + days);

    // The audit names the request; the job is idempotent; the daily job writes nothing more.
    let admin = w.db.admin_pool().await;
    let audit: serde_json::Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'leave.year_end.correct'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(audit["lapsed_x100"], json!(line.lapsed_x100 - days));
    assert_eq!(audit["leave_request_id"], json!(request.id));
    assert_eq!(approve(&w, &request).await, Applied::Ignored);
    assert_eq!(record(&w, as_of).await, 0);
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    assert_eq!(annual_line(&view, year_end).corrections.len(), 1);
}

#[tokio::test]
async fn a_late_approval_never_raises_a_lapse_hr_already_lowered() {
    let w = world().await;
    let request = stale_line_with_a_pending_request(&w).await;
    let year_end = day(2027, 1, 1);
    // HR keeps everything at that year end before the decision.
    leave::years::correct(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        w.joiner,
        &correction(year_end, 0, "Kept by agreement"),
    )
    .await
    .unwrap();
    let before = annual(&w, w.joiner, day(2027, 3, 10)).await;
    approve(&w, &request).await;
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    // Nothing lapses there any more, so nothing is written; the leave comes out of what was kept.
    let line = annual_line(&view, year_end);
    assert_eq!(line.corrections.len(), 1);
    assert_eq!(line.corrections[0].leave_request_id, None);
    let after = annual(&w, w.joiner, day(2027, 3, 10)).await;
    assert_eq!(after.forfeited_x100, before.forfeited_x100);
    assert_eq!(after.available_x100, before.available_x100);
}

#[tokio::test]
async fn a_correction_of_a_private_type_outside_its_circle_is_not_found_and_hr_s_is_audited() {
    let w = world().await;
    set(&w, "leave.balance_year", "string", json!("CALENDAR")).await;
    set(&w, "leave.annual_carry_over_max_days", "integer", json!(5)).await;
    record(&w, today()).await;
    let first = day(2025, 1, 1);
    let meta = RequestMeta::default();
    let view = leave::years::correct(
        &w.leave,
        &caller(&w.hr),
        &meta,
        w.joiner,
        &correction(first, 0, "  Approved carry-over  "),
    )
    .await
    .unwrap();
    let written = annual_line(&view, first);
    let admin = w.db.admin_pool().await;
    let audit: (serde_json::Value, serde_json::Value) = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events WHERE tenant_id = $1 AND action = 'leave.year_end.correct'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(audit.0["lapsed_x100"], json!(written.lapsed_x100));
    assert_eq!(audit.1["lapsed_x100"], json!(0));
    // The reason is stored trimmed (the 0085 CHECK counts it trimmed too).
    assert_eq!(audit.1["reason"], json!("Approved carry-over"));
    assert_eq!(written.corrections[0].reason, "Approved carry-over");

    sqlx::query("UPDATE leave_types SET private = true WHERE tenant_id = $1 AND code = 'annual'")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&admin)
        .await
        .unwrap();
    let outside = Caller {
        principal: w.hr,
        access: &WITHOUT_PAPER,
    };
    let error = leave::years::correct(
        &w.leave,
        &outside,
        &meta,
        w.joiner,
        &correction(first, 100, "Outside the circle"),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("year_end".into(), "NOT_FOUND".into())]
    );
}

#[tokio::test]
async fn the_job_reads_from_in_its_payload_and_a_schedule_without_it_never_freezes_past_year_ends()
{
    let w = world().await;
    set(&w, "leave.balance_year", "string", json!("CALENDAR")).await;
    let annual_ends = |view: &leave::years::EmployeeBalanceYear| {
        view.lines
            .iter()
            .filter(|line| line.leave_type_code == "annual")
            .map(|line| line.year_end)
            .collect::<Vec<_>>()
    };
    // A payload without `from` and no schedule: only today on, so nothing past is written.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let written = leave::years::run_year_ends(&mut tx, &json!({}), today())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(written, 0);

    // A schedule registered before q669-2 (no `from`): its first run starts on the day it was registered (never
    // after today), writes no past year end, and keeps that day in the schedule for every later run.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let spec = jobs::ScheduleSpec {
        name: leave::years::SCHEDULE,
        kind: leave::years::YEAR_END_JOB,
        payload: json!({}),
        cron: jobs::CronSchedule::saudi(leave::years::CRON).unwrap(),
        retry: jobs::Retry::UpTo(3),
    };
    jobs::upsert_schedule(&mut tx, &spec, Utc::now())
        .await
        .unwrap();
    let written = leave::years::run_year_ends(&mut tx, &json!({}), today())
        .await
        .unwrap();
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM job_schedules WHERE tenant_id = $1 AND name = 'leave.year_end'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(written, 0);
    let from: NaiveDate = payload["from"].as_str().unwrap().parse().unwrap();
    assert!(from <= today());
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    assert!(annual_ends(&view).is_empty());

    // The payload's `from` is what the run reads: from 2026-01-01, the 2025-01-01 year end stays live.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::years::run_year_ends(&mut tx, &json!({ "from": "2026-01-01" }), today())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let view = leave::years::of_employee(&w.leave, &caller(&w.hr), w.joiner)
        .await
        .unwrap();
    assert_eq!(
        annual_ends(&view),
        [CivilDate::from_ymd(2026, 1, 1).unwrap()]
    );
}
