//! T-0156: the end-of-service liability (reports) after batching the unused-leave read, against
//! the per-employee calculation it replaces, on a real PostgreSQL (TestDb). Synthetic data only.
//!
//! 40 employees: contracts with different wages, one employee without a contract (NO_CONTRACT,
//! wage 0), employees who left before the as-of date (left out) and after it, short and long
//! service, opening balances and approved annual leave. Every amount must equal, to the halala,
//! `calculate(rules, …)` fed with the per-employee `annual_available_x100` — the code path of the
//! liability before T-0156. Also: the first read on a fresh company still seeds the rules (and
//! the settlement approval type) once; later reads write nothing.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::Registry;
use access::testing::tenant_with_roles;
use chrono::{Days, NaiveDate};
use db::testing::TestDb;
use eos::rules::{ContractWage, EosInput, TerminationType, calculate, default_rules};
use people::insights::EmployeeScope;
use people::reporting::RosterFilter;
use serde_json::json;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    eos::PERMISSIONS,
]);

const EMPLOYEES: usize = 40;

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

#[tokio::test]
async fn batched_liability_equals_the_per_employee_calculation() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let annual_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM leave_types WHERE tenant_id = $1 AND code = 'annual' ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut wages = std::collections::HashMap::new();
    for i in 0..EMPLOYEES {
        let n = i as u64;
        let hire = day(2004, 3, 1)
            .checked_add_days(Days::new(n * 211 % 8000))
            .unwrap();
        // Every 6th employee has left: some before the as-of dates, some after.
        let end = (i % 6 == 5).then(|| {
            hire.checked_add_days(Days::new(500 + n * 53 % 3000))
                .unwrap()
                .min(day(2027, 6, 30))
        });
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, end_date, status, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3, $4, $5, $6) RETURNING id",
        )
        .bind(t)
        .bind(format!("L{i:03}"))
        .bind(hire)
        .bind(end)
        .bind(if end.is_some() { "INACTIVE" } else { "ACTIVE" })
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        // Employee 3 has no contract at all.
        if i != 3 {
            let basic = 300_000 + i64::try_from(i).unwrap() * 37_519;
            let housing = basic / 4;
            let other = if i % 3 == 0 { 0 } else { 12_345 };
            sqlx::query(
                "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
                 housing_allowance, other_allowances) VALUES ($1, $2, 'INDEFINITE', $3, 40, $4, $5, $6)",
            )
            .bind(t)
            .bind(id)
            .bind(hire)
            .bind(basic)
            .bind(housing)
            .bind(other)
            .execute(&mut *tx)
            .await
            .unwrap();
            wages.insert(
                id,
                ContractWage {
                    basic,
                    housing,
                    other,
                    allowances: 0,
                },
            );
        }
        if i % 4 != 0 {
            sqlx::query(
                "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100) \
                 VALUES ($1, $2, 'annual', $3, $4)",
            )
            .bind(t)
            .bind(id)
            .bind(i64::try_from(i).unwrap() * 613 % 3500 - 500)
            .bind(i64::try_from(i).unwrap() * 199 % 2000)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        for k in 0..(i % 4) {
            let start = hire
                .checked_add_days(Days::new(60 + (k as u64) * 300))
                .unwrap();
            let days: i32 = 2 + i32::try_from((i + k) % 9).unwrap();
            sqlx::query(
                "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                 end_date, days, pay_breakdown, status, decided_at) \
                 VALUES ($1, $2, $3, 'annual', $4, $5, $6, $7, $8, CASE WHEN $8 = 'PENDING' THEN NULL ELSE now() END)",
            )
            .bind(t)
            .bind(id)
            .bind(annual_id)
            .bind(start)
            .bind(
                start
                    .checked_add_days(Days::new(u64::try_from(days - 1).unwrap()))
                    .unwrap(),
            )
            .bind(days)
            .bind(json!([{ "days": days, "pay_bp": 10000 }]))
            .bind(if k == 2 { "PENDING" } else { "APPROVED" })
            .execute(&mut *tx)
            .await
            .unwrap();
        }
    }
    tx.commit().await.unwrap();

    let rules = default_rules();
    for (round, as_of) in [day(2026, 12, 11), day(2026, 12, 11), day(2024, 6, 30)]
        .into_iter()
        .enumerate()
    {
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        let rules_before: i64 =
            sqlx::query_scalar("SELECT count(*) FROM eos_rules WHERE tenant_id = $1")
                .bind(t)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        // The first read of a fresh company seeds the rules once (as before); later reads do not.
        assert_eq!(rules_before, if round == 0 { 0 } else { 1 });
        let roster = people::reporting::roster(
            &mut tx,
            &EmployeeScope::All,
            &RosterFilter {
                from: as_of,
                to: as_of,
                legal_entity_id: None,
                org_unit_id: None,
            },
        )
        .await
        .unwrap();
        let liabilities = eos::reporting::liabilities(&mut tx, &roster, as_of)
            .await
            .unwrap();
        let types: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM approval_request_types WHERE tenant_id = $1 AND code = 'eos_settlement'",
        )
        .bind(t)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(types, 1, "the setup also registered the settlement type");
        let employed: Vec<_> = roster.iter().filter(|e| e.employed_on(as_of)).collect();
        assert!(!employed.is_empty());
        assert_eq!(liabilities.items.len(), employed.len());
        let mut no_contract = 0;
        for (item, employee) in liabilities.items.iter().zip(&employed) {
            assert_eq!(item.employee_id, employee.id);
            // The per-employee calculation of the liability before T-0156.
            let shown = leave::payroll::annual_available_x100(&mut tx, employee.id, as_of)
                .await
                .unwrap();
            // What a settlement of this employee reads (T-0152 S2): the report agrees with it to the halala.
            let leave = leave::payroll::annual_days(&mut tx, employee.id, as_of)
                .await
                .unwrap();
            assert_eq!(
                leave.map(|days| days.x100),
                shown,
                "{}",
                employee.employee_code
            );
            let wage = wages.get(&employee.id).copied();
            let service_days = (as_of - employee.hire_date).num_days() + 1;
            let expected = calculate(
                &rules,
                &EosInput {
                    service_days,
                    termination: TerminationType::EmployerTermination,
                    wage: wage.unwrap_or_default(),
                    leave_available_x100: leave.map_or(0, |days| days.x100),
                    leave_available_exact: leave.map(|days| days.exact),
                    loan_outstanding: 0,
                },
            );
            assert_eq!(item.service_days, service_days);
            assert_eq!(
                item.wage_base, expected.wage_base,
                "{}",
                employee.employee_code
            );
            assert_eq!(item.award, expected.award, "{}", employee.employee_code);
            assert_eq!(item.leave_days_x100, shown.unwrap_or(0).max(0));
            assert_eq!(item.leave_encashment, expected.leave_encashment);
            assert_eq!(item.total, expected.award + expected.leave_encashment);
            let mut warnings = Vec::new();
            if wage.is_none() {
                warnings.push("NO_CONTRACT");
                no_contract += 1;
            }
            if leave.is_none() {
                warnings.push("NO_ANNUAL_LEAVE_TYPE");
            }
            assert_eq!(item.warnings, warnings);
        }
        if as_of == day(2026, 12, 11) {
            assert_eq!(
                no_contract, 1,
                "the employee without a contract is in the report"
            );
        }
        assert!(liabilities.items.iter().any(|i| i.leave_encashment > 0));
        tx.commit().await.unwrap();
    }
}
