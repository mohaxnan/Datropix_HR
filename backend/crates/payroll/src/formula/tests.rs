//! Worked examples, every refusal, and random input. The amounts are worked out by hand in the comments.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use super::parts::{Function, Operator, Part, TextValue, Variable};
use super::*;

/// Parts from a short notation: names with capitals are functions or texts in quotes, `#CODE` an item, the rest a variable.
fn parts(text: &str) -> Vec<Part> {
    let spaced: String = text
        .chars()
        .flat_map(|c| match c {
            '(' | ')' | ',' | '+' | '-' | '*' | '/' => vec![' ', c, ' '],
            c => vec![c],
        })
        .collect();
    spaced.split_whitespace().map(part).collect()
}

fn part(word: &str) -> Part {
    let symbol = match word {
        "+" => Some(Operator::Plus),
        "-" => Some(Operator::Minus),
        "*" => Some(Operator::Times),
        "/" => Some(Operator::DividedBy),
        "=" => Some(Operator::Equal),
        "<" => Some(Operator::Less),
        "<=" => Some(Operator::LessOrEqual),
        ">" => Some(Operator::More),
        ">=" => Some(Operator::MoreOrEqual),
        _ => None,
    };
    let name: Result<Function, _> = serde_json::from_value(serde_json::json!(word));
    match word {
        "(" => Part::Open,
        ")" => Part::Close,
        "," => Part::Comma,
        "TRUE" | "FALSE" => Part::Boolean {
            value: word == "TRUE",
        },
        _ if let Some(name) = symbol => Part::Operator { name },
        _ if let Ok(name) = name => Part::Function { name },
        _ if let Some(code) = word.strip_prefix('#') => Part::Item { code: code.into() },
        _ if let Some(value) = word.strip_prefix('"') => Part::Text {
            value: value.trim_end_matches('"').into(),
        },
        _ if word.starts_with(|c: char| c.is_ascii_digit() || c == '.') => {
            Part::Number { value: word.into() }
        }
        // Written small here, so that it is told from a function.
        _ => Part::Variable {
            key: word.to_ascii_uppercase(),
        },
    }
}

fn known() -> Vocabulary {
    let variables = Variable::ALL
        .into_iter()
        .filter(|variable| *variable != Variable::Multiplier)
        .collect();
    Vocabulary {
        variables,
        items: BTreeMap::from([("HOUSING".into(), true), ("PHONE".into(), false)]),
        own: "MEAL".into(),
    }
}

fn read(text: &str) -> Result<Formula, Vec<Problem>> {
    Formula::read(&parts(text), Limits::WHOLE, Some(&known()))
}

fn values(variables: &[(Variable, &str)]) -> Values {
    Values {
        variables: variables
            .iter()
            .map(|(variable, text)| {
                let value = TextValue::from_key(text)
                    .map_or_else(|| Value::Number(Exact::parse(text).unwrap()), Value::Text);
                (*variable, value)
            })
            .collect(),
        items: BTreeMap::new(),
    }
}

/// Halalas of a formula for these values.
fn pays(text: &str, with: &Values) -> Result<i64, LineProblem> {
    work_out_line(&read(text).unwrap(), with).map(|(_, halalas)| halalas)
}

#[test]
fn a_salary_by_the_kind_of_days() {
    let rule = "( fixed_amount / days_in_month ) * IF( days_type = \"VACATION\" , vacation_days , working_days )";
    let month = |kind: &str| {
        values(&[
            (Variable::FixedAmount, "7000"),
            (Variable::DaysInMonth, "31"),
            (Variable::WorkingDays, "16"),
            (Variable::VacationDays, "5"),
            (Variable::DaysType, kind),
        ])
    };
    // 7000 × 16 / 31 = 3612.9032…; 7000 × 5 / 31 = 1129.0322…
    assert_eq!(pays(rule, &month("WORKING")), Ok(361_290));
    assert_eq!(pays(rule, &month("VACATION")), Ok(112_903));
    let words = sentence(&parts(rule), "MEAL", &BTreeMap::new());
    assert_eq!(
        words.en,
        "(Amount entered for the employee ÷ Days of the month) × IF(Kind of days = Leave paid ahead, Leave days paid ahead, Days in service this month)"
    );
    assert_eq!(
        words.ar,
        "(المبلغ المحدد للموظف ÷ أيام الشهر) × إذا(نوع الأيام = إجازة صُرف راتبها مقدمًا، أيام إجازة صُرف راتبها مقدمًا، أيام الخدمة في الشهر)"
    );
}

/// A frame around the base a person chose.
#[test]
fn days_and_hours_deducted_at_a_base() {
    let hole = |text: &str| -> Vec<Option<Part>> {
        parts(text)
            .into_iter()
            .map(|part| (part != Part::Variable { key: "BASE".into() }).then_some(part))
            .collect()
    };
    let with = values(&[
        (Variable::FullPackage, "10000"),
        (Variable::BasicSalary, "7000"),
        (Variable::DaysInMonth, "30"),
        (Variable::HoursInDay, "8"),
        (Variable::Days, "2"),
        (Variable::Hours, "1.5"),
    ]);
    let pays = |frame: &str, base: &str| {
        let base = parts(base);
        assert!(Formula::read(&base, Limits::BASE, Some(&known())).is_ok());
        let whole = in_frame(&hole(frame), &base);
        let formula = Formula::read(&whole, Limits::WHOLE, Some(&known())).unwrap();
        work_out_line(&formula, &with).unwrap().1
    };
    let (day, hour) = (
        "( base / days_in_month ) * days",
        "( ( base / days_in_month ) / hours_in_day ) * hours",
    );
    // 10000 / 30 × 2 = 666.67; of basic + 500: 7500 / 30 × 2 = 500. Without the brackets 7000 + 500 / 30 would be wrong.
    assert_eq!(pays(day, "full_package"), 66_667);
    assert_eq!(pays(day, "basic_salary + 500"), 50_000);
    // 10000 / 30 / 8 × 1.5 = 62.50
    assert_eq!(pays(hour, "full_package"), 6_250);
}

#[test]
fn overtime_never_below_the_legal_hour() {
    // The company's rule: the basic hour times the rate. The law: the full hour plus half of the basic hour.
    let company = "( basic_salary / days_in_month / hours_in_day ) * rate * hours";
    let law = "( full_package / 30 / 8 + 0.5 * basic_salary / 30 / 8 ) * hours";
    let rule = format!("MAX( {company} , {law} )");
    let with = |rate: &str| {
        values(&[
            (Variable::FullPackage, "10000"),
            (Variable::BasicSalary, "7000"),
            (Variable::DaysInMonth, "30"),
            (Variable::HoursInDay, "8"),
            (Variable::Rate, rate),
            (Variable::Hours, "10"),
        ])
    };
    // 7000 / 240 × 1.5 × 10 = 437.50, the legal one (10000 + 3500) / 240 × 10 = 562.50; at 2.5: 729.1666…
    assert_eq!(pays(company, &with("1.5")), Ok(43_750));
    assert_eq!(pays(&rule, &with("1.5")), Ok(56_250));
    assert_eq!(pays(&rule, &with("2.5")), Ok(72_917));
}

/// As large as the largest rule companies use: an award by years of service with a step for every two years.
#[test]
fn a_rule_of_about_276_parts() {
    // For each step n: IF(AND(years > 2n, NOT(reason = leave)), MIN(years − 2n, 2) × wage × share, 0)
    let step = |n: u32| {
        format!(
            "IF( AND( value > {} , NOT( days_type = \"VACATION\" ) ) , MIN( value - {} , 2 ) * full_package * {} , 0 )",
            2 * n,
            2 * n,
            if n < 3 { "0.5" } else { "1" }
        )
    };
    let steps: Vec<String> = (0..7).map(step).collect();
    let rule = format!(
        "ROUND( MAX( 0 , {} ) * IF( OR( value < 2 , rate = 0 ) , 0 , IF( value <= 5 , 1 / 3 , 1 ) ) , 2 )",
        steps.join(" + ")
    );
    let list = parts(&rule);
    assert!((255..=290).contains(&list.len()), "{}", list.len());
    let with = |years: &str, kind: &str| {
        values(&[
            (Variable::Value, years),
            (Variable::FullPackage, "6000"),
            (Variable::Rate, "1"),
            (Variable::DaysType, kind),
        ])
    };
    // 11.5 years: 6 years at a half and 5.5 whole = 8.5 wages. 4 years: 2 wages, a third of it. 1 year: nothing.
    assert_eq!(pays(&rule, &with("11.5", "WORKING")), Ok(5_100_000));
    assert_eq!(pays(&rule, &with("4", "WORKING")), Ok(400_000));
    assert_eq!(pays(&rule, &with("1", "WORKING")), Ok(0));
    assert_eq!(pays(&rule, &with("11.5", "VACATION")), Ok(0));
}

#[test]
fn rounded_once_and_only_the_branch_it_takes() {
    let with = values(&[(Variable::FixedAmount, "100"), (Variable::Days, "0")]);
    // 100 / 3 × 3 is 100, not 99.99.
    assert_eq!(pays("fixed_amount / 3 * 3", &with), Ok(10_000));
    assert_eq!(
        pays("IF( days = 0 , 5 , fixed_amount / days )", &with),
        Ok(500)
    );
    assert_eq!(
        pays("IF( days > 0 , 5 , fixed_amount / days )", &with),
        Err(LineProblem::DividedByZero)
    );
    // AND and OR stop where the answer is known, so they can guard a division as IF does.
    for (rule, answer) in [
        ("IF( AND( days > 0 , 1 / days > 2 ) , 5 , 7 )", Ok(700)),
        ("IF( OR( days = 0 , 1 / days > 2 ) , 5 , 7 )", Ok(500)),
        (
            "IF( AND( days = 0 , 1 / days > 2 ) , 5 , 7 )",
            Err(LineProblem::DividedByZero),
        ),
        (
            "IF( OR( 1 / days > 2 , days = 0 ) , 5 , 7 )",
            Err(LineProblem::DividedByZero),
        ),
        ("IF( AND( days = 0 , NOT( days > 0 ) ) , 5 , 7 )", Ok(500)),
        ("IF( OR( days > 0 , days > 1 ) , 5 , 7 )", Ok(700)),
    ] {
        assert_eq!(pays(rule, &with), answer, "{rule}");
    }
    assert_eq!(pays("- 5 + 2 * 4", &with), Ok(300));
    assert_eq!(pays("10 - 4 - 3", &with), Ok(300));
    assert_eq!(pays("2 + 3 * 4", &with), Ok(1_400));
    assert_eq!(pays("- ( 2 - 3 )", &with), Ok(100));
    assert_eq!(pays("SQRT( 2 )", &with), Ok(141));
    assert_eq!(
        pays(
            "ABS( - 7.5 ) + MOD( 7 , 4 ) + FLOOR( 1.9 ) + CEIL( 1.1 )",
            &with
        ),
        Ok(1_350)
    );
    assert_eq!(
        pays(
            "ROUNDUP( 1.001 , 2 ) + ROUNDDOWN( 1.999 ) + ROUND( 1.5 )",
            &with
        ),
        Ok(401)
    );
}

#[test]
fn why_the_line_of_one_person_stops() {
    let with = values(&[(Variable::FixedAmount, "100"), (Variable::Days, "0")]);
    for (rule, problem) in [
        ("fixed_amount / days", LineProblem::DividedByZero),
        ("MOD( fixed_amount , days )", LineProblem::DividedByZero),
        ("days - 1", LineProblem::BelowZero),
        ("SQRT( days - 1 )", LineProblem::RootBelowZero),
        (
            "fixed_amount * 999999999999 * 999999999999",
            LineProblem::TooLarge,
        ),
        ("hours", LineProblem::ValueMissing),
        ("#HOUSING", LineProblem::ValueMissing),
    ] {
        assert_eq!(pays(rule, &with), Err(problem), "{rule}");
    }
}

#[test]
fn every_refusal_has_its_name_and_its_place() {
    use ProblemCode as P;
    let deep = format!("{} 1 {}", "( ".repeat(13), ") ".repeat(13));
    let long = vec!["1"; 201].join(" + ");
    let cases: Vec<(&str, P, Option<usize>)> = vec![
        ("", P::Empty, None),
        (&long, P::TooManyParts, None),
        (&deep, P::TooDeep, Some(12)),
        ("* 5", P::StartsWithOperator, Some(0)),
        ("= 5", P::StartsWithOperator, Some(0)),
        ("5 +", P::EndsWithOperator, Some(1)),
        ("-", P::EndsWithOperator, Some(0)),
        ("5 * / 2", P::OperatorsTogether, Some(2)),
        ("5 * - 2", P::OperatorsTogether, Some(2)),
        ("- - 2", P::OperatorsTogether, Some(1)),
        ("( * 5 )", P::OperatorAfterOpen, Some(1)),
        ("( 5 + )", P::OperatorBeforeClose, Some(3)),
        ("MAX( 1 , )", P::ValueMissing, Some(4)),
        ("MAX( , 1 )", P::ValueMissing, Some(2)),
        ("MAX( 1 , , 2 )", P::ValueMissing, Some(4)),
        ("MAX( 1 , * 2 )", P::ValueMissing, Some(4)),
        ("5 + ( )", P::EmptyBrackets, Some(3)),
        ("5 ( 2 )", P::OperatorMissingBeforeOpen, Some(1)),
        ("( 2 ) 5", P::OperatorMissingAfterClose, Some(3)),
        ("( 2 ) ( 5 )", P::OperatorMissingAfterClose, Some(3)),
        ("5 2", P::OperatorMissingBetweenNumbers, Some(1)),
        ("5 days", P::OperatorMissingBetweenValues, Some(1)),
        ("days #HOUSING", P::OperatorMissingBetweenValues, Some(1)),
        ("5 )", P::CloseWithoutOpen, Some(1)),
        ("( 5", P::OpenWithoutClose, Some(0)),
        ("5 / 0", P::DivisionByZero, Some(1)),
        ("5 / ( 2 - 2 )", P::DivisionByZero, Some(1)),
        ("MOD( 5 , 0 )", P::DivisionByZero, Some(0)),
        ("1.2.3", P::InvalidNumber, Some(0)),
        ("1 + weather", P::UnknownVariable, Some(2)),
        ("multiplier", P::VariableNotAllowed, Some(0)),
        ("#NOTHING", P::UnknownItem, Some(0)),
        ("#PHONE", P::ItemOff, Some(0)),
        (
            "IF( days_type = \"SUNNY\" , 1 , 2 )",
            P::UnknownText,
            Some(4),
        ),
        ("( 1 , 2 )", P::CommaOutsideFunction, Some(2)),
        ("1 , 2", P::CommaOutsideFunction, Some(1)),
        ("MAX + 1", P::FunctionWithoutBrackets, Some(1)),
        ("1 + MAX", P::FunctionWithoutBrackets, Some(2)),
        ("IF( TRUE , 1 )", P::WrongNumberOfValues, Some(0)),
        ("ABS( 1 , 2 )", P::WrongNumberOfValues, Some(0)),
        ("1 + TRUE", P::NumberExpected, Some(2)),
        ("1 + days_type", P::NumberExpected, Some(2)),
        ("IF( 1 = 1 = 1 , 1 , 2 )", P::NumberExpected, Some(3)),
        ("IF( days , 1 , 2 )", P::ConditionExpected, Some(2)),
        (
            "IF( days_type > \"WORKING\" , 1 , 2 )",
            P::TextOnlyEquals,
            Some(3),
        ),
        ("IF( days_type = 1 , 1 , 2 )", P::TextOnlyEquals, Some(3)),
        ("IF( TRUE , 1 , FALSE )", P::BranchesDiffer, Some(0)),
        ("ROUND( 1 , days )", P::InvalidDecimals, Some(4)),
        ("ROUND( 1 , 1.5 )", P::InvalidDecimals, Some(4)),
        ("ROUND( 1 , 13 )", P::InvalidDecimals, Some(4)),
        ("1 > 2", P::ResultNotNumber, None),
        ("days_type", P::ResultNotNumber, None),
    ];
    let mut seen = BTreeSet::from([P::Circle]);
    for (rule, code, at) in cases {
        let problems = read(rule).unwrap_err();
        assert!(
            problems.contains(&Problem { code, at }),
            "{rule}: {problems:?}"
        );
        seen.insert(code);
    }
    assert_eq!(seen, BTreeSet::from(ProblemCode::ALL));
    // What may start: a minus, a bracket; a minus also where a value starts.
    for good in [
        "- 5 + 7",
        "( 5 )",
        "( - 5 ) + 7",
        "MAX( - 1 , - 2 )",
        "IF( days > - 1 , 1 , 2 )",
        "#MEAL",
    ] {
        assert!(read(good).is_ok(), "{good}");
    }
}

#[test]
fn codes_and_texts_are_their_own() {
    let mut codes = BTreeSet::new();
    let mut texts = BTreeSet::new();
    for code in ProblemCode::ALL {
        assert_eq!(serde_json::to_value(code).unwrap(), code.code());
        codes.insert(code.code());
        texts.extend([code.texts().0, code.texts().1]);
    }
    assert_eq!((codes.len(), texts.len()), (33, 66));
    let of_lines: BTreeSet<_> = LineProblem::ALL.iter().map(|p| p.texts()).collect();
    assert_eq!(of_lines.len(), LineProblem::ALL.len());
    for variable in Variable::ALL {
        assert_eq!(serde_json::to_value(variable).unwrap(), variable.key());
    }
    for text in TextValue::ALL {
        assert_eq!(serde_json::to_value(text).unwrap(), text.key());
    }
}

#[test]
fn a_variable_can_be_a_condition_and_an_item_without_a_code_is_unknown() {
    let text = "IF( fixed_term_contract , 1 , 2 )";
    for (is, halalas) in [(true, 100), (false, 200)] {
        let with = Values {
            variables: BTreeMap::from([(Variable::FixedTermContract, Value::Condition(is))]),
            items: BTreeMap::new(),
        };
        assert_eq!(pays(text, &with), Ok(halalas));
    }
    for (text, code) in [
        ("fixed_term_contract + 1", ProblemCode::NumberExpected),
        ("fixed_term_contract", ProblemCode::ResultNotNumber),
    ] {
        assert_eq!(read(text).unwrap_err()[0].code, code, "{text}");
    }
    let nobody = Vocabulary {
        own: String::new(),
        ..known()
    };
    let unnamed = [Part::Item {
        code: String::new(),
    }];
    let problems = Formula::read(&unnamed, Limits::WHOLE, Some(&nobody)).unwrap_err();
    assert_eq!(problems[0].code, ProblemCode::UnknownItem);
}

#[test]
fn the_size_is_bounded_at_both_ends() {
    let chain = |values: usize| vec!["1"; values].join(" + ");
    // 30 values and 29 signs are 59 parts.
    for (values, limits, fits) in [
        (30, Limits::BASE, true),
        (31, Limits::BASE, false),
        (200, Limits::WHOLE, true),
        (201, Limits::WHOLE, false),
    ] {
        let read = Formula::read(&parts(&chain(values)), limits, None);
        assert_eq!(read.is_ok(), fits, "{values}");
    }
    let nested = |depth: usize| format!("{} 1 {}", "ABS( ".repeat(depth), ") ".repeat(depth));
    for (depth, limits, fits) in [
        (10, Limits::BASE, true),
        (11, Limits::BASE, false),
        (12, Limits::WHOLE, true),
        (13, Limits::WHOLE, false),
    ] {
        let read = Formula::read(&parts(&nested(depth)), limits, None);
        assert_eq!(read.is_ok(), fits, "{depth}");
    }
}

#[test]
fn a_circle_is_found_and_everything_else_gets_an_order() {
    let uses = |list: &[(&str, &[&str])]| -> BTreeMap<String, BTreeSet<String>> {
        list.iter()
            .map(|(code, used)| {
                let used = used.iter().map(|u| (*u).to_owned()).collect();
                ((*code).to_owned(), used)
            })
            .collect()
    };
    // Its own amount and items without a formula are no step.
    let order = order_of(&uses(&[
        ("A", &["B", "A", "FIXED"]),
        ("B", &["C"]),
        ("C", &[]),
    ]))
    .unwrap();
    assert_eq!(order, ["C", "B", "A"]);
    assert_eq!(order_of(&BTreeMap::new()).unwrap(), Vec::<String>::new());
    let two = order_of(&uses(&[("A", &["B"]), ("B", &["A"]), ("C", &[])])).unwrap_err();
    assert_eq!(two, ["A", "B"]);
    // Z only leads into the circle and is not named as a part of it.
    let long = order_of(&uses(&[
        ("A", &["Z"]),
        ("Z", &["X"]),
        ("X", &["Y"]),
        ("Y", &["Z", "X"]),
    ]));
    let circle = long.unwrap_err();
    assert!(
        !circle.contains(&"A".to_owned()) && circle.len() >= 2,
        "{circle:?}"
    );
}

/// The list as it is sent and stored.
#[test]
fn the_list_as_json() {
    let list = parts("IF( days_type = \"WORKING\" , #HOUSING * 0.1 , - 1 )");
    let json = serde_json::to_value(&list).unwrap();
    assert_eq!(
        json[0],
        serde_json::json!({"type": "FUNCTION", "name": "IF"})
    );
    assert_eq!(json[1], serde_json::json!({"type": "OPEN"}));
    assert_eq!(
        json[2],
        serde_json::json!({"type": "VARIABLE", "key": "DAYS_TYPE"})
    );
    assert_eq!(
        json[3],
        serde_json::json!({"type": "OPERATOR", "name": "EQUAL"})
    );
    assert_eq!(
        json[4],
        serde_json::json!({"type": "TEXT", "value": "WORKING"})
    );
    assert_eq!(
        json[6],
        serde_json::json!({"type": "ITEM", "code": "HOUSING"})
    );
    assert_eq!(
        json[8],
        serde_json::json!({"type": "NUMBER", "value": "0.1"})
    );
    let back: Vec<Part> = serde_json::from_value(json).unwrap();
    assert_eq!(back, list);
}

// --- random input ----------------------------------------------------------------------------------

/// A small generator with a fixed start, so a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).unwrap() % sides
    }

    fn of<'a>(&mut self, words: &[&'a str]) -> &'a str {
        words[self.roll(words.len())]
    }
}

const WORDS: [&str; 38] = [
    "(",
    ")",
    "(",
    ")",
    ",",
    "+",
    "-",
    "*",
    "/",
    "=",
    "<",
    "<=",
    ">",
    ">=",
    "IF",
    "AND",
    "OR",
    "NOT",
    "MIN",
    "MAX",
    "ROUND",
    "ROUNDUP",
    "ROUNDDOWN",
    "FLOOR",
    "CEIL",
    "ABS",
    "MOD",
    "SQRT",
    "TRUE",
    "0",
    "1.5",
    "999999999999",
    "days",
    "days_type",
    "\"WORKING\"",
    "#HOUSING",
    "fixed_amount",
    "weather",
];

fn some_values() -> Values {
    let mut with = values(&[
        (Variable::FixedAmount, "1234.56"),
        (Variable::Days, "3"),
        (Variable::DaysType, "WORKING"),
    ]);
    with.items
        .insert("HOUSING".into(), Exact::from_halalas(250_001));
    with
}

/// Any list at all: an answer, never a panic and never a loop.
#[test]
fn random_lists_are_refused_or_worked_out() {
    let (mut dice, with) = (Dice(0x5eed), some_values());
    let mut read_well = 0;
    for _ in 0..60_000 {
        let most = if dice.roll(50) == 0 { 420 } else { 9 };
        let length = 1 + dice.roll(most);
        let list: Vec<Part> = (0..length).map(|_| part(dice.of(&WORDS))).collect();
        let words = sentence(&list, "MEAL", &BTreeMap::new());
        assert!(!words.ar.is_empty() && !words.en.is_empty());
        match Formula::read(&list, Limits::WHOLE, Some(&known())) {
            Ok(formula) => {
                read_well += 1;
                let _ = work_out_line(&formula, &with);
            }
            Err(problems) => {
                assert!(!problems.is_empty());
                assert!(problems.iter().all(|p| p.at.is_none_or(|at| at < length)));
            }
        }
    }
    assert!(read_well > 100, "{read_well}");
}

/// A valid expression with the value an ordinary calculator gives it.
fn expression(dice: &mut Dice, depth: usize) -> (String, f64) {
    if depth == 0 || dice.roll(4) == 0 {
        return match dice.roll(4) {
            0 => ("fixed_amount".into(), 1234.56),
            1 => ("days".into(), 3.0),
            2 => ("#HOUSING".into(), 2500.01),
            _ => {
                let number = 1 + dice.roll(40);
                (number.to_string(), number as f64)
            }
        };
    }
    let (left, a) = expression(dice, depth - 1);
    let (right, b) = expression(dice, depth - 1);
    match dice.roll(8) {
        0 => (format!("( {left} + {right} )"), a + b),
        1 => (format!("( {left} - {right} )"), a - b),
        2 => (format!("( {left} * {right} )"), a * b),
        3 if b.abs() > 1e-6 => (format!("( {left} / {right} )"), a / b),
        4 => (format!("MIN( {left} , {right} )"), a.min(b)),
        5 => (format!("MAX( {left} , {right} )"), a.max(b)),
        6 => (format!("ABS( - {left} )"), a.abs()),
        _ => (
            format!("IF( {left} < {right} , {left} , {right} / 2 )"),
            if a < b { a } else { b / 2.0 },
        ),
    }
}

#[test]
fn random_expressions_have_the_right_value() {
    let (mut dice, with) = (Dice(0xca1c), some_values());
    let (mut compared, mut too_large) = (0, 0);
    for _ in 0..20_000 {
        let (text, expected) = expression(&mut dice, 5);
        let list = parts(&text);
        let Ok(formula) = Formula::read(&list, Limits::WHOLE, Some(&known())) else {
            // Only too many parts, or `x / 0` with numbers alone.
            continue;
        };
        match formula.work_out(&with) {
            Ok(value) => {
                let found: f64 = value.shown().parse().unwrap();
                let allowed = 1e-5 + expected.abs() * 1e-9;
                assert!(
                    (found - expected).abs() <= allowed,
                    "{text}: {found} {expected}"
                );
                compared += 1;
            }
            Err(LineProblem::TooLarge) => too_large += 1,
            Err(problem) => assert_eq!(problem, LineProblem::DividedByZero, "{text}"),
        }
    }
    assert!(
        compared > 15_000 && too_large < 2_000,
        "{compared} {too_large}"
    );
}
