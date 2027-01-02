//! An allowance paid by a formula (T-0280 S3a): what it pays, that every other payslip stays to the halala, which version a run
//! uses, and what stops a run. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use group_world::{World, caller, group, locked, meta, refused, world};
use kernel::{CivilDate, ErrorCode, Money};
use payroll::calc::PayLine;
use payroll::components::PayComponentInput;
use payroll::corrections::{self, PayslipCorrectionDraft, PayslipCorrectionStart};
use payroll::formula::Part;
use payroll::item_settings::{self, PayItemSettingInput};
use payroll::pay_groups::PayGroupMemberInput;
use payroll::pay_items::{self, PayItemCalculation, PayItemInput, PayItemKind, PayItemPatch};
use payroll::payslips::Payslip;
use payroll::runs::{EntryKind, RunEntryInput};
use payroll::sending::PayrollSendingStopCode;
use serde_json::{Value, json};
use uuid::Uuid;

const TRANSPORT: &str = "TRANSPORT";
const HOUSING: &str = "HOUSING";
const COMMISSION: &str = "COMMISSION_ALLOWANCE";

/// "a + 1" with blanks between the parts: a name with a capital is an item, one without a variable.
fn parts(text: &str) -> Vec<Part> {
    text.split_whitespace()
        .map(|word| {
            let value = match word {
                "(" => json!({"type": "OPEN"}),
                ")" => json!({"type": "CLOSE"}),
                "," => json!({"type": "COMMA"}),
                "IF" => json!({"type": "FUNCTION", "name": "IF"}),
                _ if word.starts_with(|c: char| c.is_ascii_digit()) => {
                    json!({"type": "NUMBER", "value": word})
                }
                _ if word.starts_with(|c: char| c.is_ascii_uppercase()) => {
                    json!({"type": "ITEM", "code": word})
                }
                _ if word.starts_with(|c: char| c.is_ascii_lowercase()) => {
                    json!({"type": "VARIABLE", "key": word.to_uppercase()})
                }
                "+" => json!({"type": "OPERATOR", "name": "PLUS"}),
                "-" => json!({"type": "OPERATOR", "name": "MINUS"}),
                "*" => json!({"type": "OPERATOR", "name": "TIMES"}),
                "/" => json!({"type": "OPERATOR", "name": "DIVIDED_BY"}),
                _ => json!({"type": "OPERATOR", "name": "MORE"}),
            };
            serde_json::from_value(value).unwrap()
        })
        .collect()
}

const AS_TODAY: &str = "fixed_amount / days_in_month * working_days";

/// The formula for the company or a group; None: a fixed amount.
async fn rule(w: &World, code: &str, scope: Option<Uuid>, formula: Option<&str>) {
    let (who, kind) = (caller(&w.hr), PayItemKind::Allowance);
    let now = item_settings::get(&w.module, &who, kind, code, scope)
        .await
        .unwrap();
    let input = PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(scope.is_none().then_some(now.enabled)),
        payment_way: None,
        default_payment_way: None,
        calculation: Some(if formula.is_some() {
            PayItemCalculation::Formula
        } else {
            PayItemCalculation::FixedAmount
        }),
        formula: formula.map(parts),
    };
    item_settings::set(&w.module, &who, &meta(), (kind, code), scope, &input)
        .await
        .unwrap();
}

async fn give(w: &World, who: usize, name_ar: &str, amount: i64, from: (i32, u32, u32)) {
    let input = PayComponentInput {
        code: None,
        name_ar: name_ar.into(),
        name_en: None,
        amount: Money::from_halalas(amount),
        effective_from: CivilDate::from_ymd(from.0, from.1, from.2).unwrap(),
        effective_to: None,
    };
    payroll::components::create(&w.module, &caller(&w.hr), &meta(), w.people[who], &input)
        .await
        .unwrap();
}

/// The three have transport; E1 a commission too; E3 joined on 12 January.
async fn paid_world() -> World {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for statement in [
        "UPDATE employees SET hire_date = DATE '2027-01-12' WHERE id = $1",
        "UPDATE contracts SET start_date = DATE '2027-01-12' WHERE employee_id = $1",
    ] {
        sqlx::query(statement)
            .bind(w.people[2])
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    give(&w, 0, "بدل نقل", 60_000, (2027, 1, 1)).await;
    w.commission_on().await;
    give(&w, 0, "العمولة", 33_333, (2027, 1, 1)).await;
    give(&w, 1, "بدل نقل", 40_001, (2027, 1, 1)).await;
    give(&w, 2, "بدل نقل", 50_005, (2027, 1, 12)).await;
    w
}

async fn slip(w: &World, run: Uuid, who: usize) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[who])
        .await
        .unwrap()
}

/// Everything of a payslip that is not its own row id.
fn whole(payslip: &Payslip) -> Value {
    let mut value = serde_json::to_value(payslip).unwrap();
    value.as_object_mut().unwrap().remove("id");
    value
}

/// [`whole`] without the rule of the lines.
fn figures(payslip: &Payslip) -> Value {
    let mut payslip = payslip.clone();
    for line in &mut payslip.lines {
        line.formula = None;
    }
    whole(&payslip)
}

fn line<'a>(payslip: &'a Payslip, code: &str) -> Option<&'a PayLine> {
    payslip.lines.iter().find(|line| line.code == code)
}

fn amount(payslip: &Payslip, code: &str) -> Option<i64> {
    line(payslip, code).map(|line| line.amount)
}

async fn overtime(w: &World, run: Uuid, who: usize, minutes: i32) {
    let input = RunEntryInput {
        employee_id: w.people[who],
        kind: EntryKind::Overtime,
        code: None,
        name_ar: None,
        name_en: None,
        amount: None,
        overtime_minutes: Some(minutes),
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_formula_of_today_pays_what_is_paid_today_and_nobody_elses_payslip_moves() {
    let w = paid_world().await;
    let run = {
        let group = w.default_group().await;
        w.open(group, "2027-01").await
    };
    for who in 0..3 {
        overtime(&w, run, who, 90).await;
    }
    w.calculate(run).await;
    let mut before = Vec::new();
    for who in 0..3 {
        before.push(slip(&w, run, who).await);
    }
    assert!(amount(&before[2], TRANSPORT).unwrap() < 50_005);

    rule(&w, TRANSPORT, None, Some(AS_TODAY)).await;
    assert!(w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    for (who, before) in before.iter().enumerate() {
        let now = slip(&w, run, who).await;
        assert_eq!(figures(&now), figures(before), "employee {who}");
        let said = line(&now, TRANSPORT).unwrap().formula.as_ref().unwrap();
        assert!(!said.sentence.ar.is_empty() && said.values.len() == 3);
    }

    // A formula of an allowance only the first one has: the two others are the same to the last field.
    rule(&w, TRANSPORT, None, None).await;
    rule(&w, COMMISSION, None, Some("TRANSPORT * 0.1 + 12.345")).await;
    w.calculate(run).await;
    let first = slip(&w, run, 0).await;
    // 600 * 10 % + 12.345 = 72.345, once rounded.
    assert_eq!(amount(&first, COMMISSION), Some(7_235));
    assert_eq!(amount(&first, TRANSPORT), amount(&before[0], TRANSPORT));
    for who in [1, 2] {
        assert_eq!(whole(&slip(&w, run, who).await), whole(&before[who]));
    }
    // Without a formula again, it is the payslip of the beginning.
    rule(&w, COMMISSION, None, None).await;
    w.calculate(run).await;
    for (who, before) in before.iter().enumerate() {
        assert_eq!(whole(&slip(&w, run, who).await), whole(before));
    }
    w.db.drop_database().await;
}

/// Housing of the contract by a formula: that of today moves no figure of any payslip, a lower one pays the contract, a group
/// pays its own, and social insurance stays with the contract.
#[tokio::test]
async fn housing_by_a_formula_never_pays_less_than_the_contract() {
    let w = paid_world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (who, housing) in [(0, 150_001i64), (2, 112_500)] {
        sqlx::query("UPDATE contracts SET housing_allowance = $2 WHERE employee_id = $1")
            .bind(w.people[who])
            .bind(housing)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let default = w.default_group().await;
    let run = w.open(default, "2027-01").await;
    for who in 0..3 {
        overtime(&w, run, who, 90).await;
    }
    w.calculate(run).await;
    let mut before = Vec::new();
    for who in 0..3 {
        before.push(slip(&w, run, who).await);
    }
    for (formula, raised) in [(AS_TODAY, false), ("fixed_amount * 0", true)] {
        rule(&w, HOUSING, None, Some(formula)).await;
        assert!(w.run(run).await.needs_recalculation);
        w.calculate(run).await;
        for (who, before) in before.iter().enumerate() {
            let now = slip(&w, run, who).await;
            assert_eq!(figures(&now), figures(before), "employee {who}");
            let said = line(&now, HOUSING).map(|l| l.formula.clone().unwrap().raised_to);
            let owed = amount(before, HOUSING);
            assert_eq!(said, owed.map(|owed| raised.then_some(owed)));
        }
    }
    // The second has no housing in his contract.
    assert_eq!(amount(&before[1], HOUSING), None);

    rule(&w, HOUSING, Some(default), Some("fixed_amount + 100")).await;
    w.calculate(run).await;
    let now = slip(&w, run, 0).await;
    assert_eq!(amount(&now, HOUSING), Some(160_001));
    for code in ["GOSI_EMPLOYEE", "GOSI_EMPLOYER"] {
        assert_eq!(amount(&now, code), amount(&before[0], code));
    }
    assert_eq!(
        now.facts.employment.as_ref().unwrap().monthly_wage,
        before[0].facts.employment.as_ref().unwrap().monthly_wage + 10_000
    );
    locked(&w, run).await;
    let approved = slip(&w, run, 0).await;
    assert_eq!(approved.lines, now.lines);
    rule(&w, HOUSING, Some(default), None).await;
    assert_eq!(whole(&slip(&w, run, 0).await), whole(&approved));
    w.db.drop_database().await;
}

/// The full-month pay that others read (the end of service): the same full wage as the run's, also for who joined in the month.
#[tokio::test]
async fn the_full_month_pay_is_the_one_of_the_run() {
    use payroll::full_month::{FullMonthPay, full_month_pay};
    let w = paid_world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE contracts SET housing_allowance = 120000 WHERE employee_id = ANY($1)")
        .bind(&w.people)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let read = async || {
        let day = |d| chrono::NaiveDate::from_ymd_opt(2027, 1, d).unwrap();
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let crew = people::payroll::employees_for_period(&mut tx, w.entity, day(1), day(31), None)
            .await
            .unwrap();
        let found = full_month_pay(&mut tx, &crew, day(31)).await.unwrap();
        [0, 1, 2].map(|who| {
            let contract = crew.iter().find(|e| e.id == w.people[who]).unwrap();
            let rest = contract.contract.unwrap();
            let mut pay: FullMonthPay = found[&w.people[who]].clone();
            pay.allowances.sort();
            (pay, rest.basic_salary + rest.other_allowances)
        })
    };
    let pay = |housing, allowances: &[(&str, i64)], stopped: &[&str]| FullMonthPay {
        housing,
        allowances: allowances
            .iter()
            .map(|(code, amount)| ((*code).to_owned(), *amount))
            .collect(),
        stopped: stopped.iter().map(|code| (*code).to_owned()).collect(),
    };
    let found = read().await;
    let entered = [(COMMISSION, 33_333), (TRANSPORT, 60_000)];
    assert_eq!(found[0].0, pay(120_000, &entered, &[]));
    assert_eq!(found[2].0, pay(120_000, &[(TRANSPORT, 50_005)], &[]));

    // By days and a bonus for a whole month; housing of the company is more, of the other group nothing of its own.
    let a = group(&w, "مجموعة أ").await;
    let placed = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: "2027-01".into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), a, &placed)
        .await
        .unwrap();
    rule(
        &w,
        TRANSPORT,
        None,
        Some("fixed_amount / days_in_month * working_days + IF ( working_days > 30 , 50 , 0 )"),
    )
    .await;
    rule(&w, TRANSPORT, Some(a), Some("fixed_amount * 0")).await;
    rule(&w, HOUSING, None, Some("fixed_amount + 100")).await;
    rule(&w, HOUSING, Some(a), Some("fixed_amount * 0")).await;
    let found = read().await;
    let by_rule = [(COMMISSION, 33_333), (TRANSPORT, 65_000)];
    assert_eq!(found[0].0, pay(130_000, &by_rule, &[]));
    assert_eq!(found[1].0, pay(120_000, &[(TRANSPORT, 0)], &[]));
    assert_eq!(found[2].0, pay(130_000, &[(TRANSPORT, 55_005)], &[]));
    let default = w.default_group().await;
    let runs = [w.open(default, "2027-01").await, w.open(a, "2027-01").await];
    for run in runs {
        w.calculate(run).await;
    }
    for (who, run) in [(0, runs[0]), (1, runs[1]), (2, runs[0])] {
        let (pay, rest) = &found[who];
        let allowances: i64 = pay.allowances.iter().map(|(_, amount)| amount).sum();
        let employment = slip(&w, run, who).await.facts.employment.unwrap();
        assert_eq!(employment.monthly_wage, rest + pay.housing + allowances);
    }

    // What cannot be worked out is named, with the amount entered for him.
    rule(&w, TRANSPORT, None, Some("fixed_amount - 550")).await;
    let found = read().await;
    assert_eq!(found[0].0.stopped, Vec::<String>::new());
    assert_eq!(
        found[2].0,
        pay(130_000, &[(TRANSPORT, 50_005)], &[TRANSPORT])
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_group_pays_by_its_own_formula_and_nobody_gets_an_allowance_from_a_formula() {
    let w = paid_world().await;
    let a = group(&w, "مجموعة أ").await;
    let placed = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: "2027-01".into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), a, &placed)
        .await
        .unwrap();
    let default = w.default_group().await;
    let (ours, theirs) = (w.open(default, "2027-01").await, w.open(a, "2027-01").await);
    w.calculate(ours).await;
    w.calculate(theirs).await;
    let before = (slip(&w, ours, 0).await, slip(&w, theirs, 1).await);
    rule(
        &w,
        TRANSPORT,
        Some(a),
        Some("IF ( working_days > 0 , 250 , 0 )"),
    )
    .await;
    assert!(!w.run(ours).await.needs_recalculation);
    assert!(w.run(theirs).await.needs_recalculation);
    w.calculate(ours).await;
    w.calculate(theirs).await;
    assert_eq!(whole(&slip(&w, ours, 0).await), whole(&before.0));
    let now = slip(&w, theirs, 1).await;
    assert_eq!(amount(&now, TRANSPORT), Some(25_000));
    assert_eq!(
        now.net_amount.halalas() - before.1.net_amount.halalas(),
        25_000 - 40_001
    );
    // A change of the company does not reach a group with a way of its own.
    rule(&w, TRANSPORT, None, Some("100")).await;
    assert!(w.run(ours).await.needs_recalculation);
    assert!(!w.run(theirs).await.needs_recalculation);
    // He has no commission, so its formula gives him none.
    rule(&w, COMMISSION, Some(a), Some("500")).await;
    w.calculate(theirs).await;
    assert_eq!(amount(&slip(&w, theirs, 1).await, COMMISSION), None);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_locked_run_keeps_the_formula_it_was_approved_with() {
    let w = paid_world().await;
    let default = w.default_group().await;
    rule(&w, TRANSPORT, None, Some("300")).await;
    let run = w.open(default, "2027-01").await;
    locked(&w, run).await;
    let approved = slip(&w, run, 0).await;
    assert_eq!(amount(&approved, TRANSPORT), Some(30_000));

    rule(&w, TRANSPORT, None, Some("400")).await;
    assert!(!w.run(run).await.needs_recalculation);
    assert_eq!(whole(&slip(&w, run, 0).await), whole(&approved));
    // A correction from the data of today finds no difference: the month had its own rule.
    let draft = PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Data),
        ..Default::default()
    };
    let shown = corrections::preview(&w.module, &caller(&w.hr), run, w.people[0], &draft).await;
    assert!(!shown.unwrap().changed);

    // Opened again it is still that month; the next month has the new rule.
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
    rule(&w, TRANSPORT, None, Some("450")).await;
    w.calculate(run).await;
    assert_eq!(amount(&slip(&w, run, 0).await, TRANSPORT), Some(30_000));
    locked(&w, run).await;
    let next = w.open(default, "2027-02").await;
    w.calculate(next).await;
    assert_eq!(amount(&slip(&w, next, 0).await, TRANSPORT), Some(45_000));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_formula_that_cannot_be_worked_out_stops_the_run_and_says_why() {
    let w = paid_world().await;
    let default = w.default_group().await;
    let run = w.open(default, "2027-01").await;
    // The second has no commission: a division by zero for him, and his transport below zero for the third.
    rule(
        &w,
        TRANSPORT,
        None,
        Some("fixed_amount / COMMISSION_ALLOWANCE"),
    )
    .await;
    w.calculate(run).await;
    let fine = slip(&w, run, 0).await;
    // 600 / 333.33 = 1.8000…
    assert_eq!(amount(&fine, TRANSPORT), Some(180));
    assert!(fine.facts.formula_stops.is_empty());
    let stopped = slip(&w, run, 1).await;
    assert_eq!(amount(&stopped, TRANSPORT), None);
    assert!(stopped.warnings.iter().any(|w| w == "FORMULA_STOPPED"));
    let stop = &stopped.facts.formula_stops[0];
    assert_eq!(
        serde_json::to_value(stop.problem).unwrap(),
        json!("DIVIDED_BY_ZERO")
    );
    assert!(!stop.text_ar.is_empty() && !stop.text_en.is_empty());

    let stops = payroll::sending::of_run(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(stops.items.len(), 2);
    assert!(
        stops
            .items
            .iter()
            .all(|s| s.code == PayrollSendingStopCode::FormulaStopped
                && s.formula_stops.len() == 1)
    );
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await;
    assert_eq!(sent.unwrap_err().code, ErrorCode::Conflict);

    rule(&w, TRANSPORT, None, Some("fixed_amount - 500")).await;
    refused(
        payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await,
        ErrorCode::Conflict,
        "run",
        "ENTRIES_CHANGED",
    );
    w.calculate(run).await;
    let below = slip(&w, run, 1).await;
    assert_eq!(
        serde_json::to_value(below.facts.formula_stops[0].problem).unwrap(),
        json!("BELOW_ZERO")
    );
    rule(&w, TRANSPORT, None, None).await;
    locked(&w, run).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn formulas_build_on_each_other_and_the_full_wage_follows_them() {
    let w = paid_world().await;
    let default = w.default_group().await;
    let run = w.open(default, "2027-01").await;
    overtime(&w, run, 0, 60).await;
    rule(&w, TRANSPORT, None, Some("basic_salary * 0.1")).await;
    rule(&w, COMMISSION, None, Some("TRANSPORT / 3")).await;
    w.calculate(run).await;
    let now = slip(&w, run, 0).await;
    assert_eq!(amount(&now, TRANSPORT), Some(60_000));
    assert_eq!(amount(&now, COMMISSION), Some(20_000));
    // Basic 6 000, transport 600, commission 200: the hour is 6 800 / 30 / 8, and half an hour of basic on top.
    assert_eq!(amount(&now, "OVERTIME"), Some(2_833 + 1_250));
    w.db.drop_database().await;
}

/// The code of an item never comes back (row s3a-7): a correction of a closed run that was paid by a formula with a deleted item
/// reads nothing of a new item of the same name.
#[tokio::test]
async fn a_closed_run_never_reads_a_new_item_under_the_code_of_a_deleted_one() {
    let w = paid_world().await;
    let who = caller(&w.hr);
    let a = || PayItemInput {
        kind: PayItemKind::Allowance,
        name_ar: "بدل ألف".into(),
        name_en: Some("Allowance A".into()),
        description: None,
        legal_basis: None,
        legal_basis_note: None,
    };
    let made = async || {
        pay_items::create(&w.module, &who, &meta(), &a())
            .await
            .unwrap()
    };
    let old = made().await;
    // Transport and ten times A, which nobody has.
    let rule_with_a = format!("fixed_amount + 10 * {}", old.code);
    rule(&w, TRANSPORT, None, Some(&rule_with_a)).await;
    let default = w.default_group().await;
    let run = w.open(default, "2027-01").await;
    locked(&w, run).await;
    let approved = slip(&w, run, 0).await;
    assert_eq!(amount(&approved, TRANSPORT), Some(60_000));

    // The formula goes, A becomes B, B is deleted.
    rule(&w, TRANSPORT, None, None).await;
    let patch = PayItemPatch {
        expected_version: old.version,
        name_ar: Some("بدل باء".into()),
        ..Default::default()
    };
    let b = pay_items::update(&w.module, &who, &meta(), a().kind, &old.code, &patch)
        .await
        .unwrap();
    assert_eq!(b.code, old.code);
    pay_items::delete(&w.module, &who, &meta(), a().kind, &b.code, b.version)
        .await
        .unwrap();

    // A new A is another item, and nobody can ask for the old code.
    let new = made().await;
    assert_ne!(new.code, old.code);
    let input = |code: Option<&String>| PayComponentInput {
        code: code.cloned(),
        name_ar: "بدل ألف".into(),
        name_en: None,
        amount: Money::from_halalas(7_000),
        effective_from: CivilDate::from_ymd(2027, 1, 1).unwrap(),
        effective_to: None,
    };
    let asked = async |code: Option<&String>| {
        payroll::components::create(&w.module, &who, &meta(), w.people[0], &input(code)).await
    };
    let invalid = ErrorCode::ValidationFailed;
    refused(
        asked(Some(&old.code)).await,
        invalid,
        "code",
        "UNKNOWN_CODE",
    );
    assert_eq!(asked(None).await.unwrap().code, new.code);

    // He has the new A in January now. The correction adds it as itself; the transport of the closed run stays.
    let draft = PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Data),
        ..Default::default()
    };
    let shown = corrections::preview(&w.module, &who, run, w.people[0], &draft)
        .await
        .unwrap();
    for line in &shown.figures.lines {
        let adds = if line.code == new.code { 7_000 } else { 0 };
        assert_eq!(line.difference.halalas(), adds, "{}", line.code);
        for name in [&line.name_ar, &line.name_en] {
            assert!(!name.contains("PAY_"), "a name, never a code");
        }
    }
    assert_eq!(shown.figures.net_difference.halalas(), 7_000);
    assert_eq!(whole(&slip(&w, run, 0).await), whole(&approved));
    w.db.drop_database().await;
}
