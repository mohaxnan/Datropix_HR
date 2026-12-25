//! T-0252 S4 against a real PostgreSQL (TestDb): the balance breakdown of the leave year (opening, earned, taken,
//! booked this year and next, pending, projected at year end with what the rule would take) adds up to the available
//! balance, and the sick balance shows what is left of each pay tier. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{CivilDate, FakeClock, TenantContext};
use leave::Leave;
use leave::balances::LeaveBalance;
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
    hr: Principal,
    /// Hired 2024-03-01.
    joiner: Uuid,
    /// Hired 2018-06-15 (30 days a year from 2023-06-15).
    senior: Uuid,
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

/// The clock's day: 2026-12-11 (Riyadh).
fn today() -> NaiveDate {
    day(2026, 12, 11)
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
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
    for (code, hired) in [("JOINER", "2024-03-01"), ("SENIOR", "2018-06-15")] {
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
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        leave: Leave::new(db.app_user().clone(), clock),
        db,
        tenant,
        hr,
        joiner: ids[0],
        senior: ids[1],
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

/// An opening balance of 3 days, a taken leave, a pending request, a future approved one this year and one next year.
async fn seed_file(w: &World, employee: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let annual: Uuid = sqlx::query_scalar(
        "SELECT id FROM leave_types WHERE tenant_id = $1 AND code = 'annual' ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let requests = [
        ("APPROVED", day(2026, 6, 7), day(2026, 6, 11), 5),
        ("PENDING", day(2026, 12, 20), day(2026, 12, 21), 2),
        ("APPROVED", day(2026, 12, 27), day(2026, 12, 28), 2),
        ("APPROVED", day(2027, 1, 10), day(2027, 1, 12), 3),
    ];
    for (status, start, end, days) in requests {
        sqlx::query(
            "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
             end_date, days, pay_breakdown, status, decided_at) \
             VALUES ($1, $2, $3, 'annual', $4, $5, $6, $7, $8, CASE WHEN $8 = 'PENDING' THEN NULL ELSE now() END)",
        )
        .bind(t)
        .bind(employee)
        .bind(annual)
        .bind(start)
        .bind(end)
        .bind(days)
        .bind(json!([{ "days": days, "pay_bp": 10000 }]))
        .bind(status)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    // Used = the approved days (as the decision job writes them), plus the 3-day opening balance.
    sqlx::query(
        "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100) \
         VALUES ($1, $2, 'annual', 300, 1000)",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn balances(w: &World, employee: Uuid, as_of: NaiveDate) -> Vec<LeaveBalance> {
    leave::balances::get(
        &w.leave,
        &caller(&w.hr),
        employee,
        Some(CivilDate::from_naive(as_of)),
    )
    .await
    .unwrap()
    .items
}

fn annual(items: &[LeaveBalance]) -> &LeaveBalance {
    items
        .iter()
        .find(|one| one.leave_type_code == "annual")
        .unwrap()
}

/// The figures add up to the available balance.
fn assert_adds_up(balance: &LeaveBalance) {
    let b = balance.breakdown.unwrap();
    assert_eq!(
        balance.available_x100,
        b.opening_x100 + b.earned_x100 - b.taken_x100 - b.booked_x100 - balance.pending_x100,
        "{balance:?}"
    );
}

#[tokio::test]
async fn the_breakdown_of_a_calendar_year_adds_up_and_projects_the_year_end() {
    let w = world().await;
    set(&w, "leave.balance_year", "string", json!("CALENDAR")).await;
    set(&w, "leave.annual_carry_over_max_days", "integer", json!(5)).await;
    seed_file(&w, w.joiner).await;
    let accrued = |until: NaiveDate| leave::law::accrued_x100(day(2024, 3, 1), until, 21, 30, 5);

    let items = balances(&w, w.joiner, today()).await;
    let balance = annual(&items);
    let b = balance.breakdown.unwrap();
    assert_eq!(b.year_start, CivilDate::from_ymd(2026, 1, 1).unwrap());
    assert_eq!(b.year_last_day, CivilDate::from_ymd(2026, 12, 31).unwrap());
    // 5 days carried into 2026 (the cap), earned since 1 January.
    assert_eq!(b.opening_x100, 500);
    assert_eq!(b.earned_x100, accrued(today()) - accrued(day(2026, 1, 1)));
    assert_eq!(b.taken_x100, 500);
    assert_eq!(b.booked_x100, 500);
    assert_eq!(b.booked_next_year_x100, 300);
    assert_eq!(balance.pending_x100, 200);
    assert_adds_up(balance);
    // At 2027-01-01 it will hold the 5 days, the whole year earned, less this year's approved and pending days; the
    // cap takes what is above 5 days.
    let projected = 500 + accrued(day(2027, 1, 1)) - accrued(day(2026, 1, 1)) - 700 - 200;
    assert_eq!(b.projected_year_end_x100, projected);
    assert_eq!(b.projected_lapse_x100, projected - 500);

    // The sick balance: nothing taken, every tier whole.
    let sick = items
        .iter()
        .find(|one| one.leave_type_code == "sick")
        .unwrap();
    assert!(sick.breakdown.is_none());
    let tiers = sick.tiers_left.as_ref().unwrap();
    assert!(!tiers.is_empty());
    assert!(
        tiers
            .iter()
            .all(|tier| tier.left_x100 == i64::from(tier.days) * 100)
    );
    assert_eq!(
        tiers.iter().map(|tier| tier.left_x100).sum::<i64>(),
        sick.entitled_x100
    );
    assert!(balance.tiers_left.is_none());
}

#[tokio::test]
async fn the_breakdown_adds_up_under_every_year_and_rule() {
    let w = world().await;
    seed_file(&w, w.joiner).await;
    seed_file(&w, w.senior).await;
    let settings: [(&str, Value, &str, Value); 4] = [
        (
            "leave.balance_year",
            json!("JOINING_DATE"),
            "leave.annual_year_end",
            json!("CARRY_UP_TO"),
        ),
        (
            "leave.balance_year",
            json!("CALENDAR"),
            "leave.annual_year_end",
            json!("RESET"),
        ),
        (
            "leave.balance_year",
            json!("CUSTOM"),
            "leave.annual_year_end",
            json!("CARRY_ALL"),
        ),
        (
            "leave.balance_year",
            json!("CUSTOM"),
            "leave.annual_year_end",
            json!("CARRY_UP_TO"),
        ),
    ];
    set(&w, "leave.balance_year_start", "string", json!("07-01")).await;
    for (year_key, year, rule_key, rule) in settings {
        set(&w, year_key, "string", year.clone()).await;
        set(&w, rule_key, "string", rule.clone()).await;
        for employee in [w.joiner, w.senior] {
            for as_of in [today(), day(2026, 6, 9), day(2027, 2, 1), day(2024, 3, 1)] {
                let items = balances(&w, employee, as_of).await;
                let balance = annual(&items);
                assert_adds_up(balance);
                let b = balance.breakdown.unwrap();
                assert!(
                    b.year_start <= CivilDate::from_naive(as_of),
                    "{year} {rule} {as_of}"
                );
                assert!(
                    b.year_last_day >= CivilDate::from_naive(as_of),
                    "{year} {rule} {as_of}"
                );
                if rule == json!("CARRY_ALL") {
                    assert_eq!(b.projected_lapse_x100, 0);
                }
                if rule == json!("RESET") {
                    assert_eq!(b.projected_lapse_x100, b.projected_year_end_x100.max(0));
                }
            }
        }
    }
}

#[tokio::test]
async fn the_breakdown_adds_up_with_uncounted_days_a_request_before_hire_and_a_written_year_end() {
    let w = world().await;
    set(&w, "leave.balance_year", "string", json!("CALENDAR")).await;
    set(&w, "leave.annual_carry_over_max_days", "integer", json!(5)).await;
    seed_file(&w, w.joiner).await;
    // q674-1: 4 approved days the stored total never counted; q674-2: an approved request before the hire date.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, 'annual', DATE '2024-02-10', DATE '2024-02-11', 2, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'annual' ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(t)
    .bind(w.joiner)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE leave_balances SET used_x100 = used_x100 - 400 WHERE tenant_id = $1 AND employee_id = $2")
        .bind(t)
        .bind(w.joiner)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for as_of in [today(), day(2026, 6, 9), day(2027, 2, 1), day(2024, 1, 1)] {
        assert_adds_up(annual(&balances(&w, w.joiner, as_of).await));
    }

    // q674-3: once the 2027-01-01 year end is written, a past day's projection shows its written lapse.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::years::record_year_ends(&mut tx, day(2027, 3, 10), None)
        .await
        .unwrap();
    let written: i64 = sqlx::query_scalar(
        "SELECT lapsed_x100 FROM leave_year_end_lines WHERE tenant_id = $1 AND employee_id = $2 \
         AND leave_type_code = 'annual' AND year_end = DATE '2027-01-01'",
    )
    .bind(t)
    .bind(w.joiner)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let balance = balances(&w, w.joiner, today()).await;
    let b = annual(&balance).breakdown.unwrap();
    assert_eq!(b.projected_lapse_x100, written);
    assert_adds_up(annual(&balance));
}
