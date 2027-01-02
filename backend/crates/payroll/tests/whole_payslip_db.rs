//! T-0288, condition of S1: the payslip of a group without a cut-off day is the one it was before. `whole_payslip/march_2027.json`
//! was written by the commit before the cut-off day (51cc20d7f) from the same month: absence, lateness, unpaid and reduced sick
//! leave, an entry, and a joiner. Everything of the payslip is compared; only ids are left out. Since then only the insurance branches
//! were added to it (`gosi_branches`, `social_insurance.branches`, T-0291); no amount and no name changed. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use group_world::{World, caller, meta, world};
use payroll::runs::{EntryKind, RunEntryInput};
use serde_json::{Value, json};
use uuid::Uuid;

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, d).unwrap()
}

/// `minutes` after 08:00 in Saudi Arabia.
fn at(day: NaiveDate, minutes: i64) -> DateTime<Utc> {
    day.and_hms_opt(5, 0, 0).unwrap().and_utc() + TimeDelta::minutes(minutes)
}

/// Ids are new in every database.
fn without_ids(value: &mut Value) {
    match value {
        Value::String(text) if Uuid::try_parse(text).is_ok() => *text = "id".to_owned(),
        Value::Array(items) => items.iter_mut().for_each(without_ids),
        Value::Object(fields) => fields.values_mut().for_each(without_ids),
        _ => {}
    }
}

async fn facts(w: &World) {
    let tenant = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    for (who, employee) in w.people.iter().enumerate() {
        for date in day(2, 20)
            .iter_days()
            .take_while(|date| *date <= day(4, 10))
        {
            // E1 is absent on Sunday the 28th of February and on the 9th and the 30th of March; E2 is 40 minutes late on the 16th.
            let absent = [day(2, 28), day(3, 9), day(3, 30)];
            if who == 0 && absent.contains(&date) {
                continue;
            }
            let late = if who == 1 && date == day(3, 16) {
                40
            } else {
                0
            };
            for (direction, minutes) in [("IN", late), ("OUT", 9 * 60)] {
                sqlx::query(
                    "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                     VALUES ($1, $2, $3, $4, 'MANUAL')",
                )
                .bind(tenant)
                .bind(employee)
                .bind(at(date, minutes))
                .bind(direction)
                .execute(&mut *tx)
                .await
                .unwrap();
            }
        }
    }
    // E2: three unpaid days over the end of March. E3: sick since January, past the days that are paid in full.
    for (who, code, from, to) in [
        (1, "unpaid", day(3, 30), day(4, 1)),
        (2, "sick", day(1, 20), day(3, 8)),
    ] {
        let stored = sqlx::query(
            "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
             days, pay_breakdown, status, decided_at) \
             SELECT $1, $2, id, code, $4, $5, $5 - $4 + 1, '[]', 'APPROVED', TIMESTAMPTZ '2027-01-15 09:00:00+00' \
             FROM leave_types WHERE tenant_id = $1 AND code = $3 ORDER BY effective_from DESC LIMIT 1",
        )
        .bind(tenant)
        .bind(w.people[who])
        .bind(code)
        .bind(from)
        .bind(to)
        .execute(&mut *tx)
        .await
        .unwrap();
        assert_eq!(stored.rows_affected(), 1, "{code}");
    }
    // E1 joined on the 4th.
    sqlx::query("UPDATE employees SET hire_date = '2027-03-04' WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(w.people[0])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_group_without_a_cut_off_day_pays_as_before() {
    let w = world().await;
    facts(&w).await;
    let run = w.open(w.default_group().await, "2027-03").await;
    let entry = RunEntryInput {
        employee_id: w.people[1],
        kind: EntryKind::Overtime,
        code: None,
        name_ar: None,
        name_en: None,
        amount: None,
        overtime_minutes: Some(120),
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &entry)
        .await
        .unwrap();
    w.calculate(run).await;
    let mut slips = Vec::new();
    for person in &w.people {
        let slip = payroll::payslips::get(&w.module, &caller(&w.hr), run, *person)
            .await
            .unwrap();
        let mut slip = serde_json::to_value(slip).unwrap();
        without_ids(&mut slip);
        slips.push(slip);
    }
    w.db.drop_database().await;
    let now = json!(slips);
    if std::env::var_os("WRITE_WHOLE_PAYSLIP").is_some() {
        let path = "tests/whole_payslip/march_2027.json";
        std::fs::write(path, serde_json::to_string_pretty(&now).unwrap() + "\n").unwrap();
    }
    let before: Value =
        serde_json::from_str(include_str!("whole_payslip/march_2027.json")).unwrap();
    assert_eq!(now, before);
}
