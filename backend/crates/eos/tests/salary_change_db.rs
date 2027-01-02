//! T-0278 S0 against a real PostgreSQL: the end-of-service wage is the pay of the last working day, before, on and after
//! a salary change from a date (migration 0125); the liability report reads the same pay. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Registry};
use chrono::NaiveDate;
use db::testing::TestDb;
use eos::rules::TerminationType;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    loans::PERMISSIONS,
    custody::PERMISSIONS,
    eos::PERMISSIONS,
]);

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

#[tokio::test]
async fn the_award_is_of_the_pay_on_the_last_working_day() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic Co') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let person: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'E1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2022-01-01', $2) RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2022-01-01', 48, 1000000)",
    )
    .bind(t)
    .bind(person)
    .execute(&mut *tx)
    .await
    .unwrap();
    let from = day(2027, 1, 1);
    let contract = people::pay_changes::paying_contract_on(&mut tx, person, from)
        .await
        .unwrap();
    people::pay_changes::record(
        &mut tx,
        &hr,
        &people::pay_changes::NewPay {
            employee_id: person,
            contract: &contract,
            effective_from: from,
            pay: people::pay_changes::PayAmounts {
                basic_salary: 1_200_000,
                ..contract.pay
            },
            reason: "Synthetic raise",
            allowances: &[],
            ended: &std::collections::BTreeMap::new(),
            kind: None,
            past: None,
        },
    )
    .await
    .unwrap();
    let roster = people::reporting::roster(
        &mut tx,
        &people::insights::EmployeeScope::All,
        &people::reporting::RosterFilter {
            from: day(2026, 12, 1),
            to: day(2027, 3, 31),
            legal_entity_id: None,
            org_unit_id: None,
        },
    )
    .await
    .unwrap();
    let module = eos::Eos::new(
        db.app_user().clone(),
        std::sync::Arc::new(kernel::SystemClock),
    );
    // One settlement per day tried; each is undone, because a person has one open settlement.
    for (last_day, wage) in [
        (day(2026, 12, 31), 1_000_000),
        (from, 1_200_000),
        (day(2027, 3, 15), 1_200_000),
    ] {
        sqlx::query("SAVEPOINT one")
            .execute(&mut *tx)
            .await
            .unwrap();
        let settlement = eos::settlements::create_in(
            &module,
            &mut tx,
            person,
            TerminationType::EmployerTermination,
            last_day,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(settlement.wage_base.halalas(), wage, "{last_day}");
        sqlx::query("ROLLBACK TO SAVEPOINT one")
            .execute(&mut *tx)
            .await
            .unwrap();
        let liability = eos::reporting::liabilities(&mut tx, &roster, last_day)
            .await
            .unwrap();
        assert_eq!(liability.items[0].wage_base, wage, "{last_day}");
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}
