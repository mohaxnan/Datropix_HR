//! T-0156: the batched balances (reports, end-of-service liability) against the per-employee
//! balance they replace, on a real PostgreSQL (TestDb). Synthetic data only.
//!
//! 60 employees with hire dates from 20 years ago to last month, some with an end date, adjustments
//! (positive and negative), imported used days that no request explains, APPROVED / PENDING /
//! REJECTED / CANCELLED annual and sick requests in several sick years and across
//! service years, two carry-over caps, several as-of dates. The batched result must equal the old
//! per-employee calculation field by field (to the hundredth of a day).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Registry, RoleAccess};
use chrono::{Days, NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{CivilDate, FakeClock};
use leave::Leave;
use serde_json::json;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
]);

const EMPLOYEES: usize = 60;

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

#[tokio::test]
async fn batched_balances_equal_the_per_employee_balance() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let caller = Caller {
        principal: owner,
        access: &ACCESS,
    };
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let leave = Leave::new(db.app_user().clone(), clock);
    let t = *tenant.tenant_id.as_uuid();

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let type_id = |code: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM leave_types WHERE tenant_id = $1 AND code = $2 ORDER BY effective_from DESC LIMIT 1",
        )
        .bind(t)
        .bind(code)
    };
    let annual_id = type_id("annual").fetch_one(&mut *tx).await.unwrap();
    let sick_id = type_id("sick").fetch_one(&mut *tx).await.unwrap();
    let mut ids = Vec::new();
    for i in 0..EMPLOYEES {
        let n = i as u64;
        // Hire dates spread over 20 years; every 9th employee joined last month.
        let hire = if i % 9 == 8 {
            day(2026, 11, 1)
        } else {
            day(2006, 1, 1)
                .checked_add_days(Days::new(n * 113 % 7000))
                .unwrap()
        };
        // Every 7th employee has left (end date before or after the as-of dates).
        let end = (i % 7 == 6).then(|| {
            hire.checked_add_days(Days::new(400 + n * 37 % 2000))
                .unwrap()
                .min(day(2027, 3, 1))
        });
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, end_date, status, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', $3, $4, $5, $6, $7) RETURNING id",
        )
        .bind(t)
        .bind(format!("B{i:03}"))
        .bind(if i % 2 == 0 { "MALE" } else { "FEMALE" })
        .bind(hire)
        .bind(end)
        .bind(if end.is_some() { "INACTIVE" } else { "ACTIVE" })
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
        // Adjustments and imported used days (some unexplained by requests); none for every 5th.
        if i % 5 != 0 {
            let adjustment = (i64::try_from(i).unwrap() * 731 % 4000) - 1200;
            let used = i64::try_from(i).unwrap() * 257 % 3000;
            sqlx::query(
                "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100) \
                 VALUES ($1, $2, 'annual', $3, $4)",
            )
            .bind(t)
            .bind(id)
            .bind(adjustment)
            .bind(used)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        // Requests: annual in several service years, sick in more than one sick year.
        let statuses = ["APPROVED", "PENDING", "REJECTED", "CANCELLED"];
        for k in 0..(i % 6) {
            let kk = k as u64;
            let status = statuses[(i + k) % 4];
            let (code, type_id, start) = if k % 2 == 0 {
                (
                    "annual",
                    annual_id,
                    hire.checked_add_days(Days::new(30 + kk * 250 + n * 3))
                        .unwrap(),
                )
            } else {
                (
                    "sick",
                    sick_id,
                    day(2025, 6, 1)
                        .checked_add_days(Days::new(kk * 97 + n * 11 % 300))
                        .unwrap(),
                )
            };
            let days = 1 + i64::try_from((i * 3 + k * 5) % 12).unwrap();
            let end_date = start
                .checked_add_days(Days::new(u64::try_from(days - 1).unwrap()))
                .unwrap();
            sqlx::query(
                "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                 end_date, days, pay_breakdown, status, decided_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, CASE WHEN $9 = 'PENDING' THEN NULL ELSE now() END)",
            )
            .bind(t)
            .bind(id)
            .bind(type_id)
            .bind(code)
            .bind(start)
            .bind(end_date)
            .bind(i32::try_from(days).unwrap())
            .bind(json!([{ "days": days, "pay_bp": 10000 }]))
            .bind(status)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
    }
    tx.commit().await.unwrap();

    // Default cap (30 days), then a company cap of 10 days.
    for cap in [None, Some(10)] {
        if let Some(cap) = cap {
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            sqlx::query(
                "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
                 VALUES ($1, 'leave.annual_carry_over_max_days', 'integer', $2)",
            )
            .bind(t)
            .bind(json!(cap))
            .execute(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
        for as_of in [day(2026, 12, 11), day(2025, 12, 31), day(2026, 1, 15)] {
            // Batched (what the leave report reads).
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            let facts = people::directory::employee_facts_of(&mut tx, &ids)
                .await
                .unwrap();
            assert_eq!(facts.len(), EMPLOYEES);
            let (_, batched) = leave::reporting::balances(&mut tx, &facts, as_of)
                .await
                .unwrap();
            let mut ids_with_unknown = ids.clone();
            ids_with_unknown.push(Uuid::now_v7());
            let available = leave::payroll::annual_available_for(&mut tx, &ids_with_unknown, as_of)
                .await
                .unwrap();
            // T-0152 S2: the exact days a settlement pays, from the same rows.
            let exact_days = leave::payroll::annual_days_for(&mut tx, &ids_with_unknown, as_of)
                .await
                .unwrap();
            let mut single = Vec::new();
            for id in &ids_with_unknown {
                single.push(
                    leave::payroll::annual_available_x100(&mut tx, *id, as_of)
                        .await
                        .unwrap(),
                );
            }
            tx.commit().await.unwrap();
            let mut forfeits = 0;
            for (index, id) in ids.iter().enumerate() {
                // Per employee (the old calculation, unchanged: GET /v1/leave/balances).
                let old =
                    leave::balances::get(&leave, &caller, *id, Some(CivilDate::from_naive(as_of)))
                        .await
                        .unwrap();
                // The list adds the leave-year breakdown and the tiers left (T-0252 S4); the batch does not.
                let old_items: Vec<_> = old
                    .items
                    .iter()
                    .cloned()
                    .map(|mut one| {
                        one.breakdown = None;
                        one.tiers_left = None;
                        one
                    })
                    .collect();
                assert_eq!(
                    batched.get(id),
                    Some(&old_items),
                    "employee {index}, as of {as_of}, cap {cap:?}"
                );
                forfeits += old.items.iter().filter(|b| b.forfeited_x100 > 0).count();
            }
            // The data really exercises the carry-over cap.
            assert!(forfeits > 0, "no forfeited days as of {as_of}");
            for (index, id) in ids_with_unknown.iter().enumerate() {
                assert_eq!(
                    available.get(id).copied().flatten(),
                    single[index],
                    "employee {index}"
                );
            }
            assert_eq!(available.get(ids_with_unknown.last().unwrap()), Some(&None));
            // The exact days beside the hundredths: the hundredths are the ones everybody else reads, and the
            // exact days floored to a hundredth are the same number. Only after a carry-over cap cut the balance
            // may the floor be one hundredth lower: the hundredths lapse a floored amount (the accrual of the
            // year, floored at both ends), the exact days lapse everything above the cap, so the fraction of a
            // hundredth that the floor kept past the cut is not kept there.
            let mut one_lower = 0;
            for (index, id) in ids.iter().enumerate() {
                let days = exact_days.get(id).copied().flatten().unwrap();
                assert_eq!(Some(days.x100), single[index], "employee {index}");
                let floored = days
                    .exact
                    .div_euclid(leave::payroll::EXACT_UNITS_PER_DAY / 100);
                let forfeited = batched
                    .get(id)
                    .and_then(|items| {
                        items
                            .iter()
                            .find(|b| b.leave_type_code == leave::payroll::ANNUAL_TYPE_CODE)
                    })
                    .map_or(0, |b| b.forfeited_x100);
                if forfeited == 0 {
                    assert_eq!(floored, days.x100, "employee {index}, as of {as_of}");
                } else {
                    assert!(
                        floored == days.x100 || floored == days.x100 - 1,
                        "employee {index}, as of {as_of}: {floored} beside {}",
                        days.x100
                    );
                    one_lower += usize::from(floored != days.x100);
                }
            }
            assert!(one_lower < EMPLOYEES);
            assert_eq!(
                exact_days.get(ids_with_unknown.last().unwrap()),
                Some(&None)
            );
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            let alone = leave::payroll::annual_days(&mut tx, ids[0], as_of)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(alone, exact_days.get(&ids[0]).copied().flatten());
        }
    }
}
