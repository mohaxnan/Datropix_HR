//! T-0290 S-B against a real PostgreSQL (migration 0166): a pay group states the formulas of its settlements in dated versions; one
//! below the law is refused with its case, and nothing is paid by them yet. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use eos::Eos;
use eos::formula_rules::{SettlementFormulaKind as Kind, SettlementFormulaSample};
use eos::settlement_formulas::{
    self, GroupSettlementFormulas, SettlementFormulaInput, SettlementFormulaPreview,
    SettlementFormulaPreviewInput, SettlementFormulas,
};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use payroll::formula::{LineProblem, Part};
use serde_json::json;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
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

struct World {
    db: TestDb,
    tenant: TenantContext,
    eos: Eos,
    hr: Principal,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

/// A company with one legal entity, so with one pay group. Today is 2026-12-11.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic Co')",
    )
    .bind(tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        eos: Eos::new(db.app_user().clone(), clock),
        db,
        tenant,
        hr,
    }
}

/// `AWARD_WAGE * SERVICE_YEARS`: names are variables, the rest numbers and signs.
fn parts(text: &str) -> Vec<Part> {
    text.split_whitespace()
        .map(|word| {
            let value = match word {
                "*" => json!({"type": "OPERATOR", "name": "TIMES"}),
                "/" => json!({"type": "OPERATOR", "name": "DIVIDED_BY"}),
                number if number.starts_with(|c: char| c.is_ascii_digit()) => {
                    json!({"type": "NUMBER", "value": number})
                }
                key => json!({"type": "VARIABLE", "key": key}),
            };
            serde_json::from_value(value).unwrap()
        })
        .collect()
}

fn day(month: u32, day: u32) -> CivilDate {
    CivilDate::from_ymd(2026, month, day).unwrap()
}

async fn get(w: &World, who: &Principal) -> Result<SettlementFormulas, AppError> {
    settlement_formulas::get(&w.eos, &caller(who)).await
}

async fn save(
    w: &World,
    who: &Principal,
    group: Uuid,
    (formula, text): (Kind, Option<&str>),
    from: CivilDate,
    last: Option<Uuid>,
) -> Result<GroupSettlementFormulas, AppError> {
    let input = SettlementFormulaInput {
        formula,
        effective_from: from,
        parts: text.map(parts),
        expected_last_id: last,
    };
    settlement_formulas::create(&w.eos, &caller(who), &RequestMeta::default(), group, &input).await
}

async fn preview(
    w: &World,
    who: &Principal,
    formula: Kind,
    text: &str,
    sample: Option<SettlementFormulaSample>,
) -> Result<SettlementFormulaPreview, AppError> {
    let input = SettlementFormulaPreviewInput {
        formula,
        parts: parts(text),
        effective_from: None,
        sample,
    };
    settlement_formulas::preview(&w.eos, &caller(who), &input).await
}

fn told(error: &AppError) -> Vec<(&str, &str)> {
    error
        .details
        .iter()
        .map(|one| (one.field.as_str(), one.code.as_str()))
        .collect()
}

/// (day, it states a formula, in force today, replaced, saved last) of every version of one formula.
fn versions(group: &GroupSettlementFormulas, kind: Kind) -> Vec<(String, bool, bool, bool, bool)> {
    group
        .versions
        .iter()
        .filter(|one| one.formula == kind)
        .map(|one| {
            (
                one.effective_from.to_string(),
                one.stated.is_some(),
                one.in_force,
                one.replaced,
                one.last,
            )
        })
        .collect()
}

fn last(group: &GroupSettlementFormulas, kind: Kind) -> Option<Uuid> {
    group
        .versions
        .iter()
        .find(|one| one.last && one.formula == kind)
        .map(|one| one.id)
}

#[tokio::test]
async fn the_newest_version_of_the_latest_day_counts_and_the_rules_can_come_back() {
    let w = world().await;
    let before = get(&w, &w.hr).await.unwrap();
    assert!(before.may_change && !before.in_effect);
    let kinds: Vec<Kind> = before.formulas.iter().map(|one| one.formula).collect();
    assert_eq!(kinds, Kind::ALL);
    assert_eq!(before.groups.len(), 1);
    assert!(before.groups[0].versions.is_empty());
    let group = before.groups[0].pay_group_id;
    let award = Kind::Award;
    let none = (award, None);
    let month = (award, Some("AWARD_WAGE * SERVICE_YEARS"));
    let more = (award, Some("AWARD_WAGE * SERVICE_YEARS * 1.5"));
    let row = |day: &str, states, in_force, replaced, last| {
        (day.to_owned(), states, in_force, replaced, last)
    };

    // Nothing to end yet.
    let refused = save(&w, &w.hr, group, none, day(1, 1), None)
        .await
        .unwrap_err();
    assert_eq!(told(&refused), [("parts", "NOTHING_TO_END")]);

    let one = save(&w, &w.hr, group, month, day(1, 1), None)
        .await
        .unwrap();
    assert_eq!(
        versions(&one, award),
        [row("2026-01-01", true, true, false, true)]
    );
    let stated = one.versions[0].stated.as_ref().unwrap();
    assert_eq!(
        stated.sentence.en,
        "Monthly wage of the award × Years of service"
    );
    // Somebody saved meanwhile.
    let stale = save(&w, &w.hr, group, more, day(1, 1), None)
        .await
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    assert_eq!(told(&stale), [("expected_last_id", "STALE_VERSION")]);

    // The same day again: the newest counts. Another formula of the group has versions of its own.
    let two = save(&w, &w.hr, group, more, day(1, 1), last(&one, award))
        .await
        .unwrap();
    assert_eq!(
        versions(&two, award),
        [
            row("2026-01-01", true, false, true, false),
            row("2026-01-01", true, true, false, true),
        ]
    );
    let leave = (Kind::LeaveBalance, Some("LEAVE_WAGE / 26 * LEAVE_DAYS"));
    let other = save(&w, &w.hr, group, leave, day(6, 1), None)
        .await
        .unwrap();
    assert_eq!(versions(&other, Kind::LeaveBalance).len(), 1);

    // From June on the rules of the company again, and from next year a formula.
    let three = save(&w, &w.hr, group, none, day(6, 1), last(&other, award))
        .await
        .unwrap();
    let next_year = CivilDate::from_ymd(2027, 1, 1).unwrap();
    let four = save(&w, &w.hr, group, month, next_year, last(&three, award))
        .await
        .unwrap();
    assert_eq!(
        versions(&four, award),
        [
            row("2026-01-01", true, false, true, false),
            row("2026-01-01", true, false, false, false),
            row("2026-06-01", false, true, false, false),
            row("2027-01-01", true, false, false, true),
        ]
    );
    // What is given back already is not given back twice.
    let twice = save(&w, &w.hr, group, none, day(7, 1), last(&four, award))
        .await
        .unwrap_err();
    assert_eq!(told(&twice), [("parts", "NOTHING_TO_END")]);

    let app = w.db.app_user();
    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'eos.settlement_formula.create'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited, 5);
    tx.rollback().await.unwrap();
    // Append-only: no version is changed or taken away.
    for statement in [
        "UPDATE eos_settlement_formulas SET parts = NULL",
        "DELETE FROM eos_settlement_formulas",
    ] {
        let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(statement).execute(&mut *tx).await.unwrap_err();
        let code = error.as_database_error().unwrap().code();
        assert_eq!(code.as_deref(), Some("42501"));
        tx.rollback().await.unwrap();
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_formula_below_the_law_is_refused_with_its_case() {
    let w = world().await;
    let group = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    let low = "BELOW_LEGAL_MINIMUM";
    for (kind, text, field, code) in [
        // A month for every year, but of the basic salary only.
        (Kind::Award, "BASIC_SALARY * SERVICE_YEARS", "parts", low),
        (
            Kind::LeaveBalance,
            "LEAVE_WAGE / 31 * LEAVE_DAYS",
            "parts",
            low,
        ),
        (Kind::Art77, "FULL_PACKAGE * 2", "parts", low),
        // The wage of another formula, and a word of the pay items.
        (
            Kind::LeaveBalance,
            "AWARD_WAGE / 30 * LEAVE_DAYS",
            "parts.0",
            "VARIABLE_NOT_ALLOWED",
        ),
        (
            Kind::Award,
            "AWARD_WAGE * WORKING_DAYS",
            "parts.2",
            "VARIABLE_NOT_ALLOWED",
        ),
        (Kind::Award, "AWARD_WAGE *", "parts.1", "ENDS_WITH_OPERATOR"),
        (
            Kind::LeaveBalance,
            "LEAVE_WAGE / LEAVE_DAYS",
            "parts",
            "CANNOT_BE_WORKED_OUT",
        ),
    ] {
        let refused = save(&w, &w.hr, group, (kind, Some(text)), day(1, 1), None)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::ValidationFailed);
        assert_eq!(told(&refused), [(field, code)], "{text}");
    }
    let seen = preview(&w, &w.hr, Kind::Art77, "FULL_PACKAGE * 2", None)
        .await
        .unwrap();
    assert!(!seen.valid && seen.problems.is_empty());
    let case = seen.below_law.unwrap();
    assert!(case.amount.unwrap() < case.least && case.problem.is_none());

    let good = (Kind::Award, Some("AWARD_WAGE * SERVICE_YEARS"));
    let nowhere = save(&w, &w.hr, Uuid::now_v7(), good, day(1, 1), None).await;
    assert_eq!(nowhere.unwrap_err().code, ErrorCode::NotFound);
    assert!(get(&w, &w.hr).await.unwrap().groups[0].versions.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_example_says_both_amounts_and_what_is_paid() {
    let w = world().await;
    let riyals = |amount: i64| Money::from_halalas(amount * 100);
    // 10,000 a month and 30 days of leave: a day is 1/30 of it by the rules and 1/25 by the formula.
    let sample = SettlementFormulaSample {
        monthly_wage: riyals(10_000),
        basic_salary: riyals(6_000),
        service_days: 365,
        leave_days_x100: 3_000,
        fixed_term: false,
        remaining_contract_days: 0,
    };
    let leave = Kind::LeaveBalance;
    let good = preview(
        &w,
        &w.hr,
        leave,
        "LEAVE_WAGE / 25 * LEAVE_DAYS",
        Some(sample),
    )
    .await
    .unwrap();
    assert!(good.valid && good.below_law.is_none() && good.below_rules.is_none());
    let example = good.example.unwrap();
    assert_eq!(example.amount, Some(riyals(12_000)));
    assert_eq!(example.by_rules, riyals(10_000));
    assert_eq!((example.paid, example.raised), (riyals(12_000), false));

    let low = preview(
        &w,
        &w.hr,
        leave,
        "LEAVE_WAGE / 40 * LEAVE_DAYS",
        Some(sample),
    )
    .await
    .unwrap();
    let example = low.example.unwrap();
    assert_eq!(example.amount, Some(riyals(7_500)));
    assert_eq!((example.paid, example.raised), (riyals(10_000), true));

    // Without leave it divides by zero: the rules stand in for it.
    let none = SettlementFormulaSample {
        leave_days_x100: 0,
        ..sample
    };
    let stopped = preview(&w, &w.hr, leave, "LEAVE_WAGE / LEAVE_DAYS", Some(none))
        .await
        .unwrap();
    let example = stopped.example.unwrap();
    assert_eq!(example.problem, Some(LineProblem::DividedByZero));
    assert!(example.amount.is_none() && example.problem_ar.is_some() && !example.raised);
    assert_eq!(example.paid, riyals(0));

    let wrong = SettlementFormulaSample {
        service_days: 0,
        ..sample
    };
    let refused = preview(&w, &w.hr, Kind::Award, "AWARD_WAGE", Some(wrong))
        .await
        .unwrap_err();
    assert_eq!(told(&refused), [("sample.service_days", "OUT_OF_RANGE")]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_officer_looks_and_does_not_save_and_another_company_sees_nothing() {
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let officer = member_with_role(migrator, app, w.tenant, DefaultRole::HrOfficer).await;
    let employee = member_with_role(migrator, app, w.tenant, DefaultRole::Employee).await;
    let seen = get(&w, &officer).await.unwrap();
    assert!(!seen.may_change);
    let group = seen.groups[0].pay_group_id;
    let formula = (Kind::Award, Some("AWARD_WAGE * SERVICE_YEARS"));
    preview(&w, &officer, Kind::Award, "AWARD_WAGE", None)
        .await
        .unwrap();
    for refused in [
        save(&w, &officer, group, formula, day(1, 1), None)
            .await
            .err(),
        save(&w, &employee, group, formula, day(1, 1), None)
            .await
            .err(),
        get(&w, &employee).await.err(),
        preview(&w, &employee, Kind::Award, "AWARD_WAGE", None)
            .await
            .err(),
    ] {
        assert_eq!(refused.unwrap().code, ErrorCode::Forbidden);
    }
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    assert!(get(&w, &stranger).await.unwrap().groups.is_empty());
    let theirs = save(&w, &stranger, group, formula, day(1, 1), None).await;
    assert_eq!(theirs.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}
