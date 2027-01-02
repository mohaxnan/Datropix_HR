//! What the built-in day rules pay, to the halala, as it was before the day basis could be chosen (T-0286). The amounts in
//! `tests/saved_amounts/built_in_rules.txt` were written by the code of before; a group that chose nothing must keep every one.
//! `SAVE_AMOUNTS=1 cargo test -p payroll saved_amounts` writes the file again: only on purpose, and every changed row is a payslip
//! that changes.

use std::collections::BTreeMap;

use crate::calc::{
    AttendanceMinutes, ByFormula, EarlierPay, EmployeeMonth, GosiTerms, JoinerDifference, LateRule,
    PaidLeaveDifference, SICK_LEAVE_REDUCED, SickReduction, calculate,
};
use crate::formula::{Exact, Operator, Part, Sentence, Variable};
use crate::item_base::{ABSENCE, ItemBase, LATE, OVERTIME, OwnFormula};
use crate::item_rules::LineFormula;

const SAVED: &str = include_str!("../tests/saved_amounts/built_in_rules.txt");
/// The branches the grid of [`months`] does not reach (q1085-1).
const SAVED_BRANCHES: &str = include_str!("../tests/saved_amounts/built_in_branches.txt");

/// A base of `monthly` riyals a month.
pub(crate) fn base_of(monthly: i64) -> ItemBase {
    ItemBase {
        monthly: Exact::whole(monthly),
        rule: LineFormula {
            sentence: Sentence {
                ar: String::new(),
                en: String::new(),
            },
            values: Vec::new(),
            raised_to: None,
            lowered_to: None,
        },
        problem: None,
        own: None,
        fixed: None,
    }
}

/// 7 411.37 basic, 1 853.19 housing, 333.33 other, 417.00 transport: nothing divides evenly.
pub(crate) fn person(days: i64, before: i64, employed: i64) -> EmployeeMonth {
    EmployeeMonth {
        days_in_period: days,
        employed_days: employed,
        days_before_joining: before,
        paid_leave_x100: 0,
        earlier_pay: Vec::new(),
        days_before: Vec::new(),
        basic: 741_137,
        housing: 185_319,
        other: 33_333,
        recurring: vec![("TRANSPORT".to_owned(), 41_700)],
        by_formula: BTreeMap::new(),
        bases: BTreeMap::new(),
        days_wage: None,
        weekly_hours: 48,
        work_days_per_week: 6,
        policy_hours: None,
        absent_days: 0,
        not_worked_days: 0,
        late_minutes: 0,
        unpaid_leave_days: 0,
        days_x100: None,
        sick_reduced: Vec::new(),
        overtime_minutes: 0,
        days_added: 0,
        days_deducted: 0,
        additions: Vec::new(),
        deductions: Vec::new(),
        gosi: None,
        late_rule: LateRule::default(),
        overtime_day: Default::default(),
        overtime_premium_bp: crate::calc::LEGAL_OVERTIME_PREMIUM_BP,
        minutes: AttendanceMinutes::default(),
        rules: Default::default(),
        within_the_salary: false,
    }
}

/// The days of `month` before a change of pay, `basic` a month then.
fn earlier(month: &EmployeeMonth, days: i64, basic: i64) -> Option<EarlierPay> {
    let then = EmployeeMonth {
        basic,
        ..month.clone()
    };
    (days > 0).then(|| EarlierPay::of(&then, days))
}

fn with_off(month: &mut EmployeeMonth, off: &str) {
    match off {
        "none" => {}
        "halves" => month.set_days(350, 250, 1),
        "all" => month.absent_days = month.employed_days,
        _ => {
            month.absent_days = 1;
            month.not_worked_days = 1;
            month.unpaid_leave_days = 2;
            month.sick_reduced = vec![
                SickReduction {
                    days: 2,
                    deducted_bp: 2_500,
                },
                SickReduction {
                    days: 1,
                    deducted_bp: 10_000,
                },
            ];
            month.late_minutes = 95;
            month.late_rule = LateRule {
                by_minute: true,
                allowance_minutes: 30,
            };
            month.minutes = AttendanceMinutes {
                early_leave: 20,
                short: 15,
                ..AttendanceMinutes::default()
            };
            month.overtime_minutes = 155;
            month.days_added = 2;
            month.days_deducted = 1;
            month.gosi = Some(GosiTerms {
                employee_rate_bp: 975,
                employer_rate_bp: 1_175,
                min_wage: 40_000,
                max_wage: 4_500_000,
                commission: 0,
            });
        }
    }
}

fn row(name: &str, month: &EmployeeMonth) -> String {
    let result = calculate(month);
    let lines: Vec<String> = result
        .lines
        .iter()
        .map(|line| match &line.of_code {
            Some(of) => format!("{}/{of}={}", line.code, line.amount),
            None => format!("{}={}", line.code, line.amount),
        })
        .collect();
    format!("{name} net={} {}", result.net, lines.join(" "))
}

fn months() -> Vec<String> {
    let mut rows = Vec::new();
    for days in 28..=31 {
        // (days before joining, days employed): all of it, joined on the 2nd, the 16th and the last day, left on the 16th, both.
        for (before, employed) in [
            (0, days),
            (1, days - 1),
            (15, days - 15),
            (days - 1, 1),
            (0, 16),
            (7, 13),
        ] {
            // Days at each earlier pay: none, a raise in the middle, on his last day, two raises, a cut.
            for change in ["none", "middle", "last", "two", "cut"] {
                for (off, own) in [
                    ("none", false),
                    ("halves", false),
                    ("all", false),
                    ("mixed", false),
                    ("mixed", true),
                    ("bases", false),
                ] {
                    let mut month = person(days, before, employed);
                    with_off(&mut month, off);
                    if off == "bases" {
                        month.bases = [ABSENCE, LATE, SICK_LEAVE_REDUCED, OVERTIME]
                            .map(|code| (code.to_owned(), base_of(7_000)))
                            .into();
                    }
                    if own {
                        month.paid_leave_x100 = 250;
                        month.rules.joiner_difference = JoinerDifference::OwnLines;
                        month.rules.paid_leave_difference = PaidLeaveDifference::OwnLines;
                    }
                    let then = match change {
                        "middle" => vec![(employed / 2, 600_001)],
                        "last" => vec![(employed - 1, 600_001)],
                        "two" => vec![(employed / 3, 500_003), (employed / 3, 600_001)],
                        "cut" => vec![(employed / 2, 800_009)],
                        _ => Vec::new(),
                    };
                    let then: Vec<EarlierPay> = then
                        .into_iter()
                        .filter_map(|(days, basic)| earlier(&month, days, basic))
                        .collect();
                    // Without a day before it there is no change.
                    if then.is_empty() && change != "none" {
                        continue;
                    }
                    month.set_earlier_pay(then);
                    let own = if own { "-own-lines" } else { "" };
                    rows.push(row(
                        &format!(
                            "month {days} before={before} employed={employed} {change} {off}{own}"
                        ),
                        &month,
                    ));
                }
            }
        }
    }
    rows
}

/// FULL_PACKAGE x 1.6 / DAYS_IN_MONTH / HOURS_IN_DAY x HOURS, above the floor of the law; x 1 instead of 1.6 is below it.
fn own_overtime(times: &str) -> ItemBase {
    let var = |variable: Variable| Part::Variable {
        key: variable.key().to_owned(),
    };
    let op = |name| Part::Operator { name };
    ItemBase {
        own: Some(OwnFormula {
            parts: vec![
                var(Variable::FullPackage),
                op(Operator::Times),
                Part::Number {
                    value: times.to_owned(),
                },
                op(Operator::DividedBy),
                var(Variable::DaysInMonth),
                op(Operator::DividedBy),
                var(Variable::HoursInDay),
                op(Operator::Times),
                var(Variable::Hours),
            ],
            items: BTreeMap::new(),
        }),
        ..base_of(0)
    }
}

/// `month` in which the allowance `code` is what a formula gives: `now` this month, `full` in a full one.
fn by_formula(month: &mut EmployeeMonth, code: &str, now: i64, full: i64) {
    let pays = ByFormula::Pays {
        now,
        full,
        rule: base_of(0).rule,
    };
    month.by_formula.insert(code.to_owned(), pays);
}

/// An allowance and housing worked out by a formula, a wage of days of its own, the hours of a policy and whole formulas of
/// overtime, each with and without days before joining and changes of pay.
fn branches() -> Vec<String> {
    let mut rows = Vec::new();
    for days in 28..=31 {
        for (before, employed) in [(0, days), (1, days - 1), (15, days - 15), (0, 16)] {
            for change in ["none", "middle", "last", "two"] {
                for branch in [
                    "allowance by formula",
                    "housing by formula",
                    "wage of days",
                    "hours of a policy",
                    "overtime by formula",
                    "overtime by formula below the law",
                ] {
                    let mut month = person(days, before, employed);
                    with_off(&mut month, "mixed");
                    match branch {
                        "allowance by formula" => {
                            by_formula(&mut month, "TRANSPORT", 30_011, 41_700);
                        }
                        "housing by formula" => {
                            by_formula(&mut month, "HOUSING", 200_003, 250_001);
                        }
                        "wage of days" => month.days_wage = Some(700_003),
                        "hours of a policy" => month.policy_hours = Some(6),
                        "overtime by formula" => {
                            month.bases.insert(OVERTIME.to_owned(), own_overtime("1.6"));
                        }
                        _ => {
                            month.bases.insert(OVERTIME.to_owned(), own_overtime("1"));
                        }
                    }
                    let then = match change {
                        "middle" => vec![(employed / 2, 600_001)],
                        "last" => vec![(employed - 1, 600_001)],
                        "two" => vec![(employed / 3, 500_003), (employed / 3, 600_001)],
                        _ => Vec::new(),
                    };
                    let then: Vec<EarlierPay> = then
                        .into_iter()
                        .filter_map(|(first, basic)| {
                            let mut month = month.clone();
                            // The formula gave less at the earlier pay, and the wage of days was lower.
                            for code in ["TRANSPORT", "HOUSING"] {
                                if month.by_formula.contains_key(code) {
                                    by_formula(&mut month, code, 20_003, 33_331);
                                }
                            }
                            month.days_wage = month.days_wage.map(|wage| wage - 90_001);
                            earlier(&month, first, basic)
                        })
                        .collect();
                    month.set_earlier_pay(then);
                    rows.push(row(
                        &format!(
                            "month {days} before={before} employed={employed} {change} {branch}"
                        ),
                        &month,
                    ));
                }
            }
        }
    }
    rows
}

fn compare(file: &str, saved: &str, now: &[String]) {
    if std::env::var_os("SAVE_AMOUNTS").is_some() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/saved_amounts/");
        std::fs::write(format!("{folder}{file}"), now.join("\n") + "\n").unwrap();
        return;
    }
    let saved: Vec<&str> = saved.lines().collect();
    for (now, saved) in now.iter().zip(&saved) {
        assert_eq!(now, saved);
    }
    assert_eq!(now.len(), saved.len());
}

#[test]
fn a_group_on_the_built_in_rules_keeps_every_halala() {
    let mut now = months();
    now.extend(crate::corrections::saved_examples());
    now.extend(crate::sick_review::saved_examples());
    now.extend(crate::attendance_difference::saved_examples());
    compare("built_in_rules.txt", SAVED, &now);
    compare("built_in_branches.txt", SAVED_BRANCHES, &branches());
}
