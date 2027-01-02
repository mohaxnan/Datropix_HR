//! T-0290 S-B against a real PostgreSQL (migration 0166): a pay group states the formulas of its settlements in dated versions; one
//! below the law is refused with its case, and a settlement pays by the version of his last working day, never below the rules.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use eos::Eos;
use eos::formula_rules::{
    SettlementFormulaAllowance, SettlementFormulaKind as Kind, SettlementFormulaSample,
};
use eos::rules::{EosLineKind, TerminationType};
use eos::settlement_formulas::{
    self, GroupSettlementFormulas, SettlementFormulaInput, SettlementFormulaPreview,
    SettlementFormulaPreviewInput, SettlementFormulas,
};
use eos::settlements::{
    self, GROUP_FORMULA_RAISED, GROUP_FORMULA_STOPPED, RecalculateInput, Settlement,
    SettlementExitLinesInput, SettlementInput, SettlementStatus,
};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use payroll::formula::{LineProblem, Part};
use serde_json::json;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
/// The operator's check: the facts of a request are those of its record.
const FACT_CHECK: &str = include_str!("../../../bins/api/ops/builtin_request_facts.sql");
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

/// `AWARD_WAGE * SERVICE_YEARS`: names are variables, one behind # is an allowance, the rest numbers and signs.
fn parts(text: &str) -> Vec<Part> {
    text.split_whitespace()
        .map(|word| {
            let value = match word {
                "*" => json!({"type": "OPERATOR", "name": "TIMES"}),
                "-" => json!({"type": "OPERATOR", "name": "MINUS"}),
                "+" => json!({"type": "OPERATOR", "name": "PLUS"}),
                "/" => json!({"type": "OPERATOR", "name": "DIVIDED_BY"}),
                "=" => json!({"type": "OPERATOR", "name": "EQUAL"}),
                "IF" | "MIN" | "MAX" => json!({"type": "FUNCTION", "name": word}),
                "(" => json!({"type": "OPEN"}),
                "," => json!({"type": "COMMA"}),
                ")" => json!({"type": "CLOSE"}),
                number if number.starts_with(|c: char| c.is_ascii_digit()) => {
                    json!({"type": "NUMBER", "value": number})
                }
                item if item.starts_with('#') => json!({"type": "ITEM", "code": item[1..]}),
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
    assert!(before.may_change && before.in_effect);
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
        allowances: Vec::new(),
    };
    let leave = Kind::LeaveBalance;
    let good = preview(
        &w,
        &w.hr,
        leave,
        "LEAVE_WAGE / 25 * LEAVE_DAYS",
        Some(sample.clone()),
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
        Some(sample.clone()),
    )
    .await
    .unwrap();
    let example = low.example.unwrap();
    assert_eq!(example.amount, Some(riyals(7_500)));
    assert_eq!((example.paid, example.raised), (riyals(10_000), true));

    // Without leave it divides by zero: the rules stand in for it.
    let none = SettlementFormulaSample {
        leave_days_x100: 0,
        ..sample.clone()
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

// --- paying by them ------------------------------------------------------------------------------

/// Hired on 2020-01-01 for 9,000 a month (6,000 of it basic) without an end. To his last working day, 2026-12-10, 2536 days with that day.
async fn leaver(w: &World) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         SELECT $1, 'E1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', id \
         FROM legal_entities WHERE tenant_id = $1 RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance, other_allowances) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 600000, 200000, 100000)",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100) \
         VALUES ($1, $2, 'annual', 300, 0)",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    employee
}

/// 9,000 x (5 x 0.5 + 711 / 365), by the rules.
const BY_RULES: i64 = 4_003_151;
/// 9,000 x 2536 / 365, a month for every year.
const BY_FORMULA: i64 = 6_253_151;

async fn settle(w: &World, employee_id: Uuid, termination_type: TerminationType) -> Settlement {
    let input = SettlementInput {
        employee_id,
        termination_type,
        last_working_day: day(12, 10),
        note: None,
    };
    let made = settlements::create(&w.eos, &caller(&w.hr), &RequestMeta::default(), &input)
        .await
        .unwrap();
    assert_eq!(sum(&made), made.net_amount.halalas());
    made
}

async fn cancel(w: &World, id: Uuid) {
    settlements::cancel(&w.eos, &caller(&w.hr), &RequestMeta::default(), id)
        .await
        .unwrap();
}

/// The lines are the net: whoever adds them up finds what is paid.
fn sum(settlement: &Settlement) -> i64 {
    let lines = settlement.lines.iter();
    lines
        .map(|line| match line.kind {
            EosLineKind::Earning => line.amount,
            EosLineKind::Deduction => -line.amount,
        })
        .sum()
}

fn line(settlement: &Settlement, code: &str) -> Option<i64> {
    let mut lines = settlement.lines.iter();
    lines.find(|line| line.code == code).map(|line| line.amount)
}

/// What is owed to everybody on his last working day.
async fn liabilities(w: &World) -> Vec<eos::reporting::Liability> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let on = day(12, 10).as_naive();
    let roster = people::reporting::roster(
        &mut tx,
        &people::insights::EmployeeScope::All,
        &people::reporting::RosterFilter {
            from: on,
            to: on,
            legal_entity_id: None,
            org_unit_id: None,
        },
    )
    .await
    .unwrap();
    let report = eos::reporting::liabilities(&mut tx, &roster, on)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    report.items
}

/// Somebody who may read every request and no settlement.
async fn reader_of_requests(w: &World) -> Principal {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "WITH r AS (INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, 'synthetic_reader', 'دور تجريبي', 'Synthetic role') \
         RETURNING tenant_id, id) \
         INSERT INTO role_permissions (tenant_id, role_id, permission_code) SELECT r.tenant_id, r.id, p.code FROM r, \
         (VALUES ('approvals.type.read'), ('approvals.request.read')) AS p (code)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    member(
        migrator,
        app,
        w.tenant,
        &[("synthetic_reader", DataScope::All)],
    )
    .await
}

/// The facts of a request, as it was sent.
async fn facts_of(w: &World, request: Option<Uuid>) -> serde_json::Value {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
        .bind(request.unwrap())
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

/// What the operator's check finds.
async fn facts_differ(w: &World) -> Vec<sqlx::postgres::PgRow> {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(FACT_CHECK).fetch_all(&mut *tx).await.unwrap()
}

fn warned(settlement: &Settlement, code: &str) -> bool {
    settlement.warnings.iter().any(|one| one == code)
}

#[tokio::test]
async fn a_settlement_pays_by_the_version_of_his_last_working_day() {
    let w = world().await;
    let employee = leaver(&w).await;
    let ended = TerminationType::EmployerTermination;
    let before = settle(&w, employee, ended).await;
    assert_eq!(before.award_amount.halalas(), BY_RULES);
    assert!(before.formulas.is_empty());

    let group = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    let month = (Kind::Award, Some("AWARD_WAGE * SERVICE_YEARS"));
    // From the day after his last one: not for him.
    let later = save(&w, &w.hr, group, month, day(12, 11), None)
        .await
        .unwrap();
    let again = || async {
        let input = RecalculateInput::default();
        settlements::recalculate(
            &w.eos,
            &caller(&w.hr),
            &RequestMeta::default(),
            before.id,
            &input,
        )
        .await
        .unwrap()
    };
    assert_eq!(again().await.award_amount.halalas(), BY_RULES);
    let now = save(
        &w,
        &w.hr,
        group,
        month,
        day(12, 10),
        last(&later, Kind::Award),
    )
    .await
    .unwrap();
    // His draft takes it at its next calculation. The lines of the rules stay, and one says what the formula gives above them.
    let draft = again().await;
    assert_eq!(draft.award_amount.halalas(), BY_FORMULA);
    assert_eq!(draft.award_calculated.halalas(), BY_FORMULA);
    assert_eq!(
        line(&draft, "AWARD_BY_FORMULA"),
        Some(BY_FORMULA - BY_RULES)
    );
    assert_eq!(sum(&draft), draft.net_amount.halalas());
    assert_eq!(
        draft.net_amount.halalas() - before.net_amount.halalas(),
        BY_FORMULA - BY_RULES
    );
    assert_eq!(draft.formulas.len(), 1);
    let used = &draft.formulas[0];
    assert_eq!(Some(used.version_id), last(&now, Kind::Award));
    assert_eq!(used.by_rules.halalas(), BY_RULES);
    assert!(!used.raised && used.problem.is_none());

    // The liability of the same day is the same award.
    let report = liabilities(&w).await;
    let his = report.iter().find(|one| one.employee_id == employee);
    let his = his.unwrap();
    assert_eq!(his.award, BY_FORMULA);
    assert_eq!(his.leave_encashment, draft.leave_encashment.halalas());

    // A resignation has its own formula: none is stated, so the rules pay two thirds.
    cancel(&w, before.id).await;
    let resigned = settle(&w, employee, TerminationType::Resignation).await;
    assert_eq!(resigned.award_amount.halalas(), 2_668_767);
    assert!(resigned.formulas.is_empty());
    cancel(&w, resigned.id).await;
    // A reason without an award has none by a formula.
    let dismissed = settle(&w, employee, TerminationType::Art80Dismissal).await;
    assert_eq!(dismissed.award_amount.halalas(), 0);
    w.db.drop_database().await;
}

/// The cases of the saving are no proof: this formula passes them all and gives one riyal to whoever served exactly as long as he.
#[tokio::test]
async fn a_formula_that_is_low_for_him_is_raised_and_his_approver_hears_it() {
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    member_with_role(migrator, app, w.tenant, DefaultRole::Owner).await;
    let employee = leaver(&w).await;
    let group = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    let dip = "IF ( SERVICE_DAYS = 2536 , 1 , AWARD_WAGE * SERVICE_YEARS )";
    let saved = save(&w, &w.hr, group, (Kind::Award, Some(dip)), day(1, 1), None)
        .await
        .unwrap();

    let draft = settle(&w, employee, TerminationType::EmployerTermination).await;
    assert_eq!(draft.award_amount.halalas(), BY_RULES);
    assert_eq!(line(&draft, "AWARD_BY_FORMULA"), None);
    assert!(draft.warnings.iter().any(|w| w == GROUP_FORMULA_RAISED));
    let used = &draft.formulas[0];
    assert!(used.raised);
    assert_eq!(used.amount, Some(Money::from_halalas(100)));
    assert_eq!(used.calculated.halalas(), BY_RULES);

    let sent = settlements::submit(&w.eos, &caller(&w.hr), &RequestMeta::default(), draft.id)
        .await
        .unwrap();
    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    let facts: serde_json::Value =
        sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(sent.approval_request_id.unwrap())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(facts["award_by_formula"], 100);
    assert_eq!(facts["award_raised_to_rules"], BY_RULES);

    // q1112-1: who reads requests and no settlements sees that there is one, and no amount of it.
    let reader = reader_of_requests(&w).await;
    let request = sent.approval_request_id.unwrap();
    let seen = approvals::requests::get(&w.eos.approvals, &caller(&reader), request)
        .await
        .unwrap();
    assert!(seen.facts_withheld);
    let seen = seen.request.facts.as_object().unwrap();
    assert!(seen.contains_key("service_days"));
    for amount in ["net_amount", "award_by_formula", "award_raised_to_rules"] {
        assert!(!seen.contains_key(amount), "{amount}");
    }
    assert!(facts_differ(&w).await.is_empty());
    // The liability report says it too.
    let report = liabilities(&w).await;
    assert_eq!(report[0].award, BY_RULES);
    assert!(report[0].warnings.contains(&GROUP_FORMULA_RAISED));

    // A later version of the same day changes nothing of what was sent.
    let month = (Kind::Award, Some("AWARD_WAGE * SERVICE_YEARS"));
    save(
        &w,
        &w.hr,
        group,
        month,
        day(1, 1),
        last(&saved, Kind::Award),
    )
    .await
    .unwrap();
    let read = settlements::get(&w.eos, &caller(&w.hr), draft.id)
        .await
        .unwrap();
    assert_eq!(read.status, SettlementStatus::PendingApproval);
    assert_eq!(read.award_amount.halalas(), BY_RULES);
    assert_eq!(read.formulas, draft.formulas);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_amount_of_the_contract_stands_before_the_formula_of_article_77() {
    let w = world().await;
    let employee = leaver(&w).await;
    let group = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    let unlawful = TerminationType::Art77Unlawful;
    // 9,000 / 2 x 2536 / 365
    let by_law = 3_126_575;
    let plain = settle(&w, employee, unlawful).await;
    assert_eq!(plain.compensation.halalas(), by_law);
    cancel(&w, plain.id).await;

    // A month for every year and two months more; of a fixed term its days and two months.
    let text = "FULL_PACKAGE * 2 + IF ( FIXED_TERM_CONTRACT , FULL_PACKAGE / 30 * REMAINING_CONTRACT_DAYS , FULL_PACKAGE * SERVICE_YEARS )";
    save(&w, &w.hr, group, (Kind::Art77, Some(text)), day(1, 1), None)
        .await
        .unwrap();
    let draft = settle(&w, employee, unlawful).await;
    let by_formula = 1_800_000 + BY_FORMULA;
    assert_eq!(draft.compensation.halalas(), by_formula);
    // The law's amount stays beside it: what the amount of a contract is judged by.
    assert_eq!(
        draft.compensation_calculated,
        Some(Money::from_halalas(by_law))
    );
    let lines = draft.lines.iter();
    let rates: Vec<_> = lines
        .filter(|line| line.code == "ART_77_COMPENSATION")
        .map(|line| line.rate.as_deref())
        .collect();
    assert_eq!(rates, [Some("GROUP_FORMULA")]);

    let typed = SettlementExitLinesInput {
        contract_compensation: Some(Money::from_halalas(5_000_000)),
        ..SettlementExitLinesInput::default()
    };
    let (hr, meta) = (caller(&w.hr), RequestMeta::default());
    let said = settlements::resolve_exit_lines_of(&w.eos, &hr, &meta, draft.id, &typed)
        .await
        .unwrap();
    assert_eq!(said.compensation.halalas(), 5_000_000);
    assert_eq!(said.formulas[0].calculated.halalas(), by_formula);
    assert_eq!(
        said.compensation_calculated,
        Some(Money::from_halalas(by_law))
    );
    w.db.drop_database().await;
}

/// q1112-4, -8: a formula that divides by zero for him and a formula of the leave balance. The rules stand in for the first, and the
/// approver hears it.
#[tokio::test]
async fn a_formula_that_cannot_be_worked_out_for_him_is_said() {
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    member_with_role(migrator, app, w.tenant, DefaultRole::Owner).await;
    let employee = leaver(&w).await;
    let ended = TerminationType::EmployerTermination;
    let plain = settle(&w, employee, ended).await;
    let leave = plain.leave_encashment.halalas();
    assert!(leave > 0);
    cancel(&w, plain.id).await;
    let group = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    let zero = "AWARD_WAGE * SERVICE_YEARS / ( SERVICE_DAYS - 2536 ) * ( SERVICE_DAYS - 2536 )";
    save(&w, &w.hr, group, (Kind::Award, Some(zero)), day(1, 1), None)
        .await
        .unwrap();
    let double = (Kind::LeaveBalance, Some("LEAVE_WAGE / 15 * LEAVE_DAYS"));
    save(&w, &w.hr, group, double, day(1, 1), None)
        .await
        .unwrap();

    let draft = settle(&w, employee, ended).await;
    assert_eq!(draft.award_amount.halalas(), BY_RULES);
    assert!(warned(&draft, GROUP_FORMULA_STOPPED) && !warned(&draft, GROUP_FORMULA_RAISED));
    assert_eq!(draft.formulas[0].problem, Some(LineProblem::DividedByZero));
    // Rounded once, so twice the rounded amount of the rules to a halala.
    let paid = draft.leave_encashment.halalas();
    assert!((paid - 2 * leave).abs() <= 1, "{paid} and {leave}");
    assert_eq!(line(&draft, "LEAVE_BY_FORMULA"), Some(paid - leave));
    let report = liabilities(&w).await;
    assert!(report[0].warnings.contains(&GROUP_FORMULA_STOPPED));

    let sent = settlements::submit(&w.eos, &caller(&w.hr), &RequestMeta::default(), draft.id)
        .await
        .unwrap();
    let facts = facts_of(&w, sent.approval_request_id).await;
    assert_eq!(facts["formulas_not_worked_out"], 1);
    assert!(facts.get("award_by_formula").is_none());
    assert!(facts_differ(&w).await.is_empty());
    w.db.drop_database().await;
}

/// q1112-2: a formula of Art. 77 that is too low for him is raised and said, until the amount of his contract is typed: that one is paid.
#[tokio::test]
async fn a_raised_compensation_is_not_said_while_the_contract_fixes_it() {
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    member_with_role(migrator, app, w.tenant, DefaultRole::Owner).await;
    let employee = leaver(&w).await;
    let group = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    let dip = "IF ( SERVICE_DAYS = 2536 , 1 , FULL_PACKAGE * 2 + IF ( FIXED_TERM_CONTRACT , FULL_PACKAGE / 30 * REMAINING_CONTRACT_DAYS , \
               FULL_PACKAGE * SERVICE_YEARS ) )";
    save(&w, &w.hr, group, (Kind::Art77, Some(dip)), day(1, 1), None)
        .await
        .unwrap();
    let draft = settle(&w, employee, TerminationType::Art77Unlawful).await;
    assert_eq!(draft.compensation.halalas(), 3_126_575);
    assert!(warned(&draft, GROUP_FORMULA_RAISED));

    let typed = SettlementExitLinesInput {
        contract_compensation: Some(Money::from_halalas(5_000_000)),
        ..SettlementExitLinesInput::default()
    };
    let (hr, meta) = (caller(&w.hr), RequestMeta::default());
    let said = settlements::resolve_exit_lines_of(&w.eos, &hr, &meta, draft.id, &typed)
        .await
        .unwrap();
    assert_eq!(said.compensation.halalas(), 5_000_000);
    assert!(said.formulas[0].raised, "what it gave stays readable");
    assert!(!warned(&said, GROUP_FORMULA_RAISED));
    let sent = settlements::submit(&w.eos, &hr, &meta, draft.id)
        .await
        .unwrap();
    let facts = facts_of(&w, sent.approval_request_id).await;
    assert!(facts.get("compensation_by_formula").is_none());
    assert!(facts.get("compensation_raised_to_rules").is_none());
    assert!(facts_differ(&w).await.is_empty());
    w.db.drop_database().await;
}

/// q1112-8: two pay groups with formulas of their own: he is paid by the one of his group in the month of his last working day.
#[tokio::test]
async fn each_pay_group_pays_by_its_own_formula() {
    let w = world().await;
    let employee = leaver(&w).await;
    let first = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let second: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) SELECT $1, id, 'مجموعة أخرى' FROM legal_entities \
         WHERE tenant_id = $1 RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for (group, text) in [
        (first, "AWARD_WAGE * SERVICE_YEARS"),
        (second, "AWARD_WAGE * SERVICE_YEARS * 2"),
    ] {
        save(&w, &w.hr, group, (Kind::Award, Some(text)), day(1, 1), None)
            .await
            .unwrap();
    }
    let ended = TerminationType::EmployerTermination;
    let draft = settle(&w, employee, ended).await;
    assert_eq!(draft.award_amount.halalas(), BY_FORMULA);
    cancel(&w, draft.id).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_members (tenant_id, legal_entity_id, employee_id, pay_group_id, from_month) \
         SELECT $1, legal_entity_id, id, $3, DATE '2026-12-01' FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(second)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let moved = settle(&w, employee, ended).await;
    // 9,000 x 2536 / 365 x 2, rounded once.
    assert_eq!(moved.award_amount.halalas(), 12_506_301);
    cancel(&w, moved.id).await;

    // He goes to another legal entity the day after: the formula of his last working day stays, in the settlement and in the report.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Synthetic Two') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // As `people::employees::update` writes it.
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
         SELECT tenant_id, id, 'TRANSFER', DATE '2026-12-11', jsonb_build_array(jsonb_build_object('field', \
           'legal_entity_id', 'before', legal_entity_id, 'after', $2::uuid)) FROM employees WHERE id = $1",
    )
    .bind(employee)
    .bind(other)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET legal_entity_id = $2 WHERE id = $1")
        .bind(employee)
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let left = settle(&w, employee, ended).await;
    assert_eq!(left.award_amount.halalas(), 12_506_301);
    assert_eq!(liabilities(&w).await[0].award, 12_506_301);
    w.db.drop_database().await;
}

/// An allowance of the company in use, and one that is off.
async fn two_allowances(w: &World) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en, stopped_at) \
         VALUES ($1, 'PHONE_X', 'بدل هاتف خاص', 'Own phone', NULL), ($1, 'OLD_X', 'بدل قديم', NULL, now())",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// ML-1206: each of the four formulas offers the allowances in use, and takes them in an example and in a version.
#[tokio::test]
async fn the_formulas_offer_the_allowances_in_use() {
    let w = world().await;
    two_allowances(&w).await;
    let seen = get(&w, &w.hr).await.unwrap();
    for base in &seen.formulas {
        let of = |code: &str| base.words.items.iter().find(|item| item.code == code);
        let phone = of("PHONE_X").unwrap();
        assert_eq!(
            (phone.name_ar.as_str(), phone.name_en.as_str()),
            ("بدل هاتف خاص", "Own phone")
        );
        assert!(of("HOUSING").is_some() && of("TRANSPORT").is_some());
        assert!(of("OLD_X").is_none() && of("BASIC").is_none());
    }
    let group = seen.groups[0].pay_group_id;
    for (kind, text) in [
        (Kind::Award, "AWARD_WAGE * SERVICE_YEARS + #PHONE_X"),
        (
            Kind::ResignationAward,
            "AWARD_WAGE * SERVICE_YEARS + #PHONE_X",
        ),
        (
            Kind::LeaveBalance,
            "( LEAVE_WAGE + #PHONE_X ) / 30 * LEAVE_DAYS",
        ),
        (
            Kind::Art77,
            "FULL_PACKAGE * 2 + #PHONE_X + IF ( FIXED_TERM_CONTRACT , FULL_PACKAGE / 30 * REMAINING_CONTRACT_DAYS , \
             FULL_PACKAGE * SERVICE_YEARS )",
        ),
    ] {
        let shown = preview(&w, &w.hr, kind, text, None).await.unwrap();
        assert!(shown.valid, "{kind:?}");
        assert!(shown.sentence.en.contains("Own phone"));
        // The same with 300 a month of it: only what the formula gives for the allowance is more.
        let have = SettlementFormulaSample {
            allowances: vec![SettlementFormulaAllowance {
                code: "PHONE_X".into(),
                amount: Money::from_halalas(30_000),
            }],
            ..shown.example.as_ref().unwrap().sample.clone()
        };
        let with = preview(&w, &w.hr, kind, text, Some(have)).await.unwrap();
        let amount = |preview: &SettlementFormulaPreview| {
            let example = preview.example.as_ref().unwrap();
            example.amount.unwrap().halalas()
        };
        let more = amount(&with) - amount(&shown);
        // 15 days of leave are half a month.
        let expected = if kind == Kind::LeaveBalance {
            15_000
        } else {
            30_000
        };
        assert_eq!(more, expected, "{kind:?}");
        let saved = save(&w, &w.hr, group, (kind, Some(text)), day(1, 1), None)
            .await
            .unwrap();
        let version = saved.versions.iter().find(|one| one.formula == kind);
        let stated = version.unwrap().stated.as_ref().unwrap();
        assert_eq!(stated.sentence, shown.sentence);
    }
    for (text, field, code) in [
        ("AWARD_WAGE * SERVICE_YEARS + #OLD_X", "parts.4", "ITEM_OFF"),
        (
            "AWARD_WAGE * SERVICE_YEARS + #NOBODY_X",
            "parts.4",
            "UNKNOWN_ITEM",
        ),
        // Somebody may have an allowance that is not named: the whole wage is the monthly wage.
        (
            "( BASIC_SALARY + #HOUSING + #PHONE_X ) * SERVICE_YEARS",
            "parts",
            "BELOW_LEGAL_MINIMUM",
        ),
        // Too low only for somebody who has it.
        (
            "( AWARD_WAGE - #PHONE_X ) * ( MIN ( SERVICE_YEARS , 5 ) * 0.5 + MAX ( SERVICE_YEARS - 5 , 0 ) )",
            "parts",
            "BELOW_LEGAL_MINIMUM",
        ),
    ] {
        let before = get(&w, &w.hr).await.unwrap();
        let expected = last(&before.groups[0], Kind::Award);
        let formula = (Kind::Award, Some(text));
        let refused = save(&w, &w.hr, group, formula, day(1, 1), expected)
            .await
            .unwrap_err();
        assert_eq!(told(&refused), [(field, code)], "{text}");
    }
    w.db.drop_database().await;
}

/// ML-1206: the amount of his last working day counts, 0 when he has none, and still when the allowance is switched off later.
#[tokio::test]
async fn an_allowance_of_the_formula_counts_as_on_his_last_working_day() {
    let w = world().await;
    let employee = leaver(&w).await;
    let ended = TerminationType::EmployerTermination;
    let group = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    two_allowances(&w).await;
    let text = "AWARD_WAGE * SERVICE_YEARS + #PHONE_X * 2";
    let saved = save(&w, &w.hr, group, (Kind::Award, Some(text)), day(1, 1), None)
        .await
        .unwrap();
    // He does not have it.
    let without = settle(&w, employee, ended).await;
    assert_eq!(without.award_amount.halalas(), BY_FORMULA);
    assert!(without.formulas[0].problem.is_none());
    cancel(&w, without.id).await;

    // 300 a month from December on; 500 from the day after his last one, which does not count.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from, effective_to) \
         VALUES ($1, $2, 'PHONE_X', 'بدل هاتف خاص', 'Own phone', 30000, DATE '2026-12-01', DATE '2026-12-10'), \
                ($1, $2, 'PHONE_X', 'بدل هاتف خاص', 'Own phone', 50000, DATE '2026-12-11', NULL)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 9,300 x 2536 / 365 + 2 x 300: it counts in the wage as before, and where the formula names it.
    let due = 6_521_589;
    let with = settle(&w, employee, ended).await;
    assert_eq!(with.award_amount.halalas(), due);
    let said = &with.formulas[0].sentence.en;
    assert!(said.contains("Own phone"), "{said}");
    assert_eq!(liabilities(&w).await[0].award, due);
    cancel(&w, with.id).await;

    assert!(get(&w, &w.hr).await.unwrap().items_off.is_empty());

    // Switched off for new people: he still has it, and the saved formula still counts it. A new version cannot name it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_allowances SET stopped_at = now() WHERE code = 'PHONE_X'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let off = settle(&w, employee, ended).await;
    assert_eq!(off.award_amount.halalas(), due);
    assert!(off.formulas[0].sentence.en.contains("Own phone"));
    // It is named for who looks at the formula (q1203-2), and no longer offered.
    let seen = get(&w, &w.hr).await.unwrap();
    let named: Vec<_> = seen
        .items_off
        .iter()
        .map(|item| (item.code.as_str(), item.name_en.as_str()))
        .collect();
    assert_eq!(named, [("PHONE_X", "Own phone")]);
    let offered = seen.formulas.iter().flat_map(|base| &base.words.items);
    assert!(offered.into_iter().all(|item| item.code != "PHONE_X"));
    assert_eq!(liabilities(&w).await[0].award, due);
    let again = save(
        &w,
        &w.hr,
        group,
        (Kind::Award, Some(text)),
        day(6, 1),
        last(&saved, Kind::Award),
    )
    .await
    .unwrap_err();
    assert_eq!(told(&again), [("parts.4", "ITEM_OFF")]);
    w.db.drop_database().await;
}

/// ML-1206: housing and the other allowances of the contract can be named too.
#[tokio::test]
async fn a_formula_names_the_housing_of_his_contract() {
    let w = world().await;
    let employee = leaver(&w).await;
    let ended = TerminationType::EmployerTermination;
    let plain = settle(&w, employee, ended).await;
    cancel(&w, plain.id).await;
    let group = get(&w, &w.hr).await.unwrap().groups[0].pay_group_id;
    let text = "LEAVE_WAGE / 30 * LEAVE_DAYS + #HOUSING + #OTHER * 2";
    let formula = (Kind::LeaveBalance, Some(text));
    save(&w, &w.hr, group, formula, day(1, 1), None)
        .await
        .unwrap();
    let draft = settle(&w, employee, ended).await;
    // 2,000 of housing and twice 1,000.
    let more = draft.leave_encashment.halalas() - plain.leave_encashment.halalas();
    assert!((more - 400_000).abs() <= 1, "{more}");
    assert_eq!(draft.award_amount.halalas(), BY_RULES);
    w.db.drop_database().await;
}
