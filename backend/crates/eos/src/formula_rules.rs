//! The formulas of a settlement (T-0290 S-B), pure: what each may be made of, today's rules written as a formula, and whether a
//! formula gives less than the law.
//!
//! - **Four formulas**, one at a time, per pay group: the award, the award on a resignation, the leave balance and the
//!   compensation of Art. 77. They are read and worked out by the engine of the pay items ([`payroll::formula`]).
//! - **One monthly wage each.** The rules count the award and the leave balance on two wages ([`EosRules::wage_components`],
//!   [`EosRules::leave_wage_components`]) and Art. 77 on a third, the full one. So every formula knows only its own, and a wrong
//!   one is refused when it is saved.
//! - **The law is a floor.** [`compare`] works a formula out for fixed cases and for each against the law and against the
//!   company's rules. It is a guard for whoever writes the formula, no proof: what protects an employee is the comparison with
//!   his own case when the settlement is calculated.
//! - **Allowances** (ML-1206). A formula may also name the allowances of the company: the amount of a month on the last working day, as it
//!   counts in his wage ([`crate::wage`]); 0 for somebody who does not have it. One that is switched off later stays in the formula and
//!   counts for whoever still has it. A fixed case tries a formula without any of them, and with all but the basic salary as one of them.
//! - Money is rounded to the halala once per formula; the rules round each period of service. [`ROUNDING`] is the largest
//!   difference that makes, and no formula is called lower for it.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{CivilDate, Money};
use payroll::components::MAX_AMOUNT;
use payroll::formula::{
    Exact, Formula, Function, ItemName, Limits, LineProblem, Operator, Part, Sentence, Value,
    Values, Variable, sentence, work_out_line,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::exit_lines::{self, ART77_DAYS_PER_YEAR, ART77_MINIMUM_MONTHS, CompensationTerm};
use crate::rules::{
    AwardPolicy, ContractWage, EosInput, EosResult, EosRules, LEAVE_EXACT_PER_DAY, TerminationType,
    calculate, default_rules,
};

/// Halalas. See the module text.
pub const ROUNDING: i64 = 2;

/// What a formula of a settlement works out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementFormulaKind {
    /// The end-of-service award for every reason but a resignation. A reason without an award has none with a formula either.
    Award,
    /// The award of somebody who resigned, its reduction included. A resignation under Art. 87 is paid by AWARD.
    ResignationAward,
    /// The unused annual leave.
    LeaveBalance,
    /// The compensation for an end without a valid reason.
    #[serde(rename = "ART_77")]
    Art77,
}

impl SettlementFormulaKind {
    pub const ALL: [SettlementFormulaKind; 4] = [
        SettlementFormulaKind::Award,
        SettlementFormulaKind::ResignationAward,
        SettlementFormulaKind::LeaveBalance,
        SettlementFormulaKind::Art77,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            SettlementFormulaKind::Award => "AWARD",
            SettlementFormulaKind::ResignationAward => "RESIGNATION_AWARD",
            SettlementFormulaKind::LeaveBalance => "LEAVE_BALANCE",
            SettlementFormulaKind::Art77 => "ART_77",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.db_value() == value)
    }

    /// The article of the Labour Law that sets its least amount.
    pub const fn article(self) -> &'static str {
        match self {
            SettlementFormulaKind::Award => "84",
            SettlementFormulaKind::ResignationAward => "85",
            SettlementFormulaKind::LeaveBalance => "111",
            SettlementFormulaKind::Art77 => "77",
        }
    }

    /// The one monthly wage it is counted on.
    pub const fn wage(self) -> Variable {
        match self {
            SettlementFormulaKind::Award | SettlementFormulaKind::ResignationAward => {
                Variable::AwardWage
            }
            SettlementFormulaKind::LeaveBalance => Variable::LeaveWage,
            SettlementFormulaKind::Art77 => Variable::FullPackage,
        }
    }

    /// Everything it may name.
    pub fn variables(self) -> Vec<Variable> {
        let own: &[Variable] = match self {
            SettlementFormulaKind::Award | SettlementFormulaKind::ResignationAward => &[],
            SettlementFormulaKind::LeaveBalance => &[Variable::LeaveDays],
            SettlementFormulaKind::Art77 => {
                &[Variable::FixedTermContract, Variable::RemainingContractDays]
            }
        };
        let all = [
            self.wage(),
            Variable::BasicSalary,
            Variable::ServiceYears,
            Variable::ServiceDays,
        ];
        [all.as_slice(), own].concat()
    }
}

/// An allowance of an example.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementFormulaAllowance {
    /// `code` of a part ITEM.
    pub code: String,
    /// A month, in halalas.
    pub amount: Money,
}

/// The numbers a formula is worked out with. Of a contract without an end only that it has none counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementFormulaSample {
    /// The monthly wage of this formula: AWARD_WAGE, LEAVE_WAGE, or for ART_77 FULL_PACKAGE.
    pub monthly_wage: Money,
    pub basic_salary: Money,
    pub service_days: i32,
    /// Hundredths of a day. Only LEAVE_BALANCE reads it.
    #[serde(default)]
    pub leave_days_x100: i32,
    /// The contract has an end. Only ART_77 reads it, and the next one.
    #[serde(default)]
    pub fixed_term: bool,
    /// From after the last working day to the end of the contract, a whole month as 30 days.
    #[serde(default)]
    pub remaining_contract_days: i32,
    /// The allowances he has, for a formula that names them: one that is not here counts 0. They are a part of `monthly_wage`, which is
    /// not compared with them. Empty when left out.
    #[serde(default)]
    pub allowances: Vec<SettlementFormulaAllowance>,
}

impl SettlementFormulaSample {
    pub(crate) fn items(&self) -> Items {
        let allowances = self.allowances.iter();
        allowances
            .map(|one| (one.code.clone(), one.amount.halalas()))
            .collect()
    }
}

/// Code of an allowance → halalas a month. One that is not here is one he does not have.
pub type Items = BTreeMap<String, i64>;

/// One person as his settlement knows him.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Case {
    /// Halalas a month: the wage [`SettlementFormulaKind::wage`] names.
    pub wage: i64,
    pub basic: i64,
    pub service_days: i64,
    /// In 1/36500 of a day.
    pub leave_exact: i64,
    /// `Some`: a fixed term with that many days left.
    pub term_days: Option<i64>,
}

impl From<&SettlementFormulaSample> for Case {
    fn from(sample: &SettlementFormulaSample) -> Self {
        Case {
            wage: sample.monthly_wage.halalas(),
            basic: sample.basic_salary.halalas(),
            service_days: i64::from(sample.service_days),
            leave_exact: i64::from(sample.leave_days_x100) * (LEAVE_EXACT_PER_DAY / 100),
            term_days: sample
                .fixed_term
                .then_some(i64::from(sample.remaining_contract_days)),
        }
    }
}

/// The halalas `formula` gives for `case` with the allowances `items`, in service years of `days_per_year` days.
pub fn amount(
    formula: &Formula,
    case: &Case,
    items: &Items,
    days_per_year: i64,
) -> Result<i64, LineProblem> {
    let number = |number: Option<Exact>| number.map(Value::Number).ok_or(LineProblem::TooLarge);
    let wage = Value::Number(Exact::from_halalas(case.wage));
    let values = Values {
        variables: [
            (Variable::AwardWage, wage),
            (Variable::LeaveWage, wage),
            (Variable::FullPackage, wage),
            (
                Variable::BasicSalary,
                Value::Number(Exact::from_halalas(case.basic)),
            ),
            (
                Variable::ServiceDays,
                Value::Number(Exact::whole(case.service_days)),
            ),
            (
                Variable::ServiceYears,
                number(Exact::new(
                    i128::from(case.service_days),
                    i128::from(days_per_year),
                ))?,
            ),
            (
                Variable::LeaveDays,
                number(Exact::new(
                    i128::from(case.leave_exact),
                    i128::from(LEAVE_EXACT_PER_DAY),
                ))?,
            ),
            (
                Variable::RemainingContractDays,
                Value::Number(Exact::whole(case.term_days.unwrap_or(0))),
            ),
            (
                Variable::FixedTermContract,
                Value::Condition(case.term_days.is_some()),
            ),
        ]
        .into(),
        items: formula
            .items()
            .into_iter()
            .map(|code| {
                let amount = items.get(code).copied().unwrap_or(0);
                (code.to_owned(), Exact::from_halalas(amount))
            })
            .collect(),
    };
    let (_, halalas) = work_out_line(formula, &values)?;
    if halalas > MAX_AMOUNT {
        return Err(LineProblem::AboveMaximum);
    }
    Ok(halalas)
}

/// The halalas `rules` give for `case` without a formula.
pub fn by_rules(kind: SettlementFormulaKind, rules: &EosRules, case: &Case) -> i64 {
    let result = |termination| {
        calculate(
            rules,
            &EosInput {
                service_days: case.service_days,
                termination,
                // The wage of the formula as it stands: no part of it is left out again.
                wage: ContractWage {
                    allowances: case.wage,
                    ..ContractWage::default()
                },
                leave_available_x100: 0,
                leave_available_exact: Some(case.leave_exact),
                loan_outstanding: 0,
            },
        )
    };
    match kind {
        SettlementFormulaKind::Award => result(TerminationType::EmployerTermination).award,
        SettlementFormulaKind::ResignationAward => result(TerminationType::Resignation).award,
        SettlementFormulaKind::LeaveBalance => {
            result(TerminationType::EmployerTermination).leave_encashment
        }
        SettlementFormulaKind::Art77 => {
            let term = match case.term_days {
                Some(remaining_days) => CompensationTerm::Fixed { remaining_days },
                None => CompensationTerm::Indefinite {
                    service_days: case.service_days,
                    days_per_year: rules.days_per_year,
                },
            };
            exit_lines::compensation(case.wage, term, None).amount
        }
    }
}

/// What a formula of his pay group did in one settlement, kept with it as it was calculated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementFormulaUse {
    pub formula: SettlementFormulaKind,
    /// The version in getSettlementFormulas that was in force for his group on the last working day.
    pub version_id: Uuid,
    pub effective_from: CivilDate,
    pub parts: Vec<Part>,
    pub sentence: Sentence,
    /// What it gives for him. Null: it cannot be worked out with his numbers, and the rules pay (`problem` says why).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<LineProblem>,
    /// `problem` in words.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem_en: Option<String>,
    /// What the rules give for him without it: never less is paid.
    pub by_rules: Money,
    /// The larger of the two. Of ART_77 it is not what is paid while `contract_compensation` is typed.
    pub calculated: Money,
    /// The formula gives less than the rules, so the amount was raised to theirs: say it with `amount` and `by_rules`.
    pub raised: bool,
}

impl SettlementFormulaUse {
    /// Is an amount paid by it? The one of Art. 77 pays nothing while the amount of the contract is typed: then nobody is told what it did
    /// (q1112-2).
    pub fn counts(&self, compensation_typed: bool) -> bool {
        !(compensation_typed && self.formula == SettlementFormulaKind::Art77)
    }
}

/// The wage, the service, the leave and the contract of one person, and the formulas of his pay group.
pub struct Person<'a> {
    pub termination: TerminationType,
    pub basic: i64,
    /// His allowances on his last working day ([`crate::wage::LastWage::items`]).
    pub items: Items,
    pub service_days: i64,
    pub leave_exact: i64,
    /// As [`Case::term_days`].
    pub term_days: Option<i64>,
    pub days_per_year: i64,
    /// What his group states for a formula on his last working day.
    pub stated: &'a (dyn Fn(SettlementFormulaKind) -> Option<&'a StatedFormula> + Sync),
}

impl Person<'_> {
    /// The formula `kind` for him, counted on `wage`, whose rules give `by_rules`. `None`: his group states none.
    pub fn use_of(
        &self,
        kind: SettlementFormulaKind,
        wage: i64,
        by_rules: i64,
    ) -> Option<SettlementFormulaUse> {
        let stated = (self.stated)(kind)?;
        let case = Case {
            wage,
            basic: self.basic,
            service_days: self.service_days,
            leave_exact: self.leave_exact,
            term_days: self.term_days,
        };
        let person = (&case, &self.items);
        Some(apply(kind, stated, person, self.days_per_year, by_rules))
    }

    /// The formulas of his award and of his leave balance, for what `rules` gave him in `result`.
    pub fn of_result(
        &self,
        rules: &EosRules,
        result: &EosResult,
    ) -> (Option<SettlementFormulaUse>, Option<SettlementFormulaUse>) {
        let policy = rules
            .awards
            .get(&self.termination)
            .copied()
            .unwrap_or(self.termination.default_policy());
        let award = match (self.termination, policy) {
            // No award for this reason: no formula gives one.
            (_, AwardPolicy::None) => None,
            (TerminationType::Resignation, _) => Some(SettlementFormulaKind::ResignationAward),
            _ => Some(SettlementFormulaKind::Award),
        };
        (
            award.and_then(|kind| self.use_of(kind, result.wage_base, result.award)),
            self.use_of(
                SettlementFormulaKind::LeaveBalance,
                result.leave_wage,
                result.leave_encashment,
            ),
        )
    }
}

/// A version of a formula as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatedFormula {
    pub version_id: Uuid,
    pub from: NaiveDate,
    pub parts: Vec<Part>,
    /// The names of the allowances, for its sentence.
    pub names: BTreeMap<String, ItemName>,
}

/// `stated` for `case` with his allowances, whose rules give `by_rules`: the larger of the two. A formula that cannot be worked out for him, or not be
/// read, changes nothing and says so.
pub fn apply(
    kind: SettlementFormulaKind,
    stated: &StatedFormula,
    (case, items): (&Case, &Items),
    days_per_year: i64,
    by_rules: i64,
) -> SettlementFormulaUse {
    // It was checked when it was saved: one that cannot be read now names a value that is not there.
    let given = Formula::read(&stated.parts, Limits::WHOLE, None)
        .map_err(|_| LineProblem::ValueMissing)
        .and_then(|formula| amount(&formula, case, items, days_per_year));
    let texts = given.err().map(LineProblem::texts);
    SettlementFormulaUse {
        formula: kind,
        version_id: stated.version_id,
        effective_from: CivilDate::from_naive(stated.from),
        parts: stated.parts.clone(),
        sentence: sentence(&stated.parts, "", &stated.names),
        amount: given.ok().map(Money::from_halalas),
        problem: given.err(),
        problem_ar: texts.map(|(ar, _)| ar.to_owned()),
        problem_en: texts.map(|(_, en)| en.to_owned()),
        by_rules: Money::from_halalas(by_rules),
        calculated: Money::from_halalas(given.map_or(by_rules, |given| given.max(by_rules))),
        raised: given.is_ok_and(|given| given + ROUNDING < by_rules),
    }
}

/// A case in which a formula gives too little, or nothing that can be worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooLow {
    pub sample: SettlementFormulaSample,
    pub formula: Result<i64, LineProblem>,
    pub least: i64,
}

/// The first case of each comparison.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Below the law, or not to be worked out: the formula is refused.
    pub law: Option<TooLow>,
    /// Below the company's rules in force, with an amount: he is paid by the rules then.
    pub rules: Option<TooLow>,
}

/// `formula` in every fixed case, against the law and against `rules`.
pub fn compare(kind: SettlementFormulaKind, formula: &Formula, rules: &EosRules) -> Comparison {
    let law = default_rules();
    let mut found = Comparison::default();
    let named: Vec<&str> = formula.items().into_iter().collect();
    let cases = samples(kind, rules.days_per_year)
        .enumerate()
        .flat_map(|(at, sample)| {
            let with = with_one_of(&named, at, &sample);
            [Some(sample), with].into_iter().flatten()
        });
    for sample in cases {
        let case = Case::from(&sample);
        let given = amount(formula, &case, &sample.items(), rules.days_per_year);
        let low = |least: i64| {
            let enough = given.is_ok_and(|given| given + ROUNDING >= least);
            (!enough).then(|| TooLow {
                sample: sample.clone(),
                formula: given,
                least,
            })
        };
        if found.law.is_none() {
            found.law = low(by_rules(kind, &law, &case));
        }
        if found.rules.is_none() && given.is_ok() {
            found.rules = low(by_rules(kind, rules, &case));
        }
        if found.law.is_some() && found.rules.is_some() {
            break;
        }
    }
    found
}

/// The case `at` once more, with everything but the basic salary as one of the allowances `named`: each in its turn, so that one formula
/// with many allowances takes twice the time and no more.
fn with_one_of(
    named: &[&str],
    at: usize,
    sample: &SettlementFormulaSample,
) -> Option<SettlementFormulaSample> {
    let rest = sample.monthly_wage.halalas() - sample.basic_salary.halalas();
    // The wages of one case follow each other: the turn moves with the case and with the wage.
    let turn = (at / WAGES.len() + at % WAGES.len()).checked_rem(named.len())?;
    (rest > 0).then(|| SettlementFormulaSample {
        allowances: vec![SettlementFormulaAllowance {
            code: named[turn].to_owned(),
            amount: Money::from_halalas(rest),
        }],
        ..sample.clone()
    })
}

/// Monthly wage and basic salary, in halalas: all of it basic, half and less, and amounts that are not round.
const WAGES: [(i64, i64); 4] = [
    (400_000, 400_000),
    (1_000_000, 250_000),
    (1_234_567, 700_001),
    (6_000_000, 3_000_000),
];
/// The law's year, which the steps of Arts. 84 and 85 are counted in.
const LAW_YEAR: i64 = 365;
const YEARS: i64 = 40;

/// The days around the end of every year of service, and the middle of each.
fn service_days(days_per_year: i64) -> Vec<i32> {
    let mut days: Vec<i32> = [LAW_YEAR, days_per_year]
        .into_iter()
        .flat_map(|year| {
            (0..=YEARS).flat_map(move |years| {
                let end = years * year;
                [end - 1, end, end + 1, end + year / 2]
            })
        })
        .filter(|days| *days >= 1)
        .filter_map(|days| i32::try_from(days).ok())
        .collect();
    days.sort_unstable();
    days.dedup();
    days
}

/// The fixed cases of a formula.
fn samples(
    kind: SettlementFormulaKind,
    days_per_year: i64,
) -> impl Iterator<Item = SettlementFormulaSample> {
    // (service days, leave days x100, days left of a fixed term)
    let cases: Vec<(i32, i32, Option<i32>)> = match kind {
        SettlementFormulaKind::Award | SettlementFormulaKind::ResignationAward => {
            service_days(days_per_year)
                .into_iter()
                .map(|days| (days, 0, None))
                .collect()
        }
        SettlementFormulaKind::LeaveBalance => [1, 200, 730, 1_826, 3_650, 14_600]
            .into_iter()
            .flat_map(|days| {
                [0, 33, 100, 1_050, 2_100, 3_000, 4_567, 9_000, 30_000]
                    .map(|leave| (days, leave, None))
            })
            .collect(),
        SettlementFormulaKind::Art77 => {
            let fixed = [1, 800, 4_000].into_iter().flat_map(|days| {
                [
                    0, 1, 29, 30, 45, 59, 60, 61, 90, 180, 360, 365, 720, 1_080, 1_800,
                ]
                .map(|left| (days, 0, Some(left)))
            });
            service_days(days_per_year)
                .into_iter()
                .map(|days| (days, 0, None))
                .chain(fixed)
                .collect()
        }
    };
    cases.into_iter().flat_map(|(service_days, leave, left)| {
        WAGES.map(|(wage, basic)| SettlementFormulaSample {
            monthly_wage: Money::from_halalas(wage),
            basic_salary: Money::from_halalas(basic),
            service_days,
            leave_days_x100: leave,
            fixed_term: left.is_some(),
            remaining_contract_days: left.unwrap_or(0),
            allowances: Vec::new(),
        })
    })
}

/// The example of a formula when nobody typed one.
pub fn example(kind: SettlementFormulaKind) -> SettlementFormulaSample {
    SettlementFormulaSample {
        monthly_wage: Money::from_halalas(1_000_000),
        basic_salary: Money::from_halalas(700_000),
        // Seven years.
        service_days: 2_555,
        leave_days_x100: if kind == SettlementFormulaKind::LeaveBalance {
            1_500
        } else {
            0
        },
        fixed_term: false,
        remaining_contract_days: 0,
        allowances: Vec::new(),
    }
}

// --- today's rules as a formula ------------------------------------------------------------------

fn number(value: i64) -> Part {
    Part::Number {
        value: value.to_string(),
    }
}

/// Basis points as a share: 5000 is 0.5.
fn share(basis_points: i64) -> Part {
    let text = format!("{}.{:04}", basis_points / 10_000, basis_points % 10_000);
    Part::Number {
        value: text.trim_end_matches('0').trim_end_matches('.').to_owned(),
    }
}

fn word(variable: Variable) -> Part {
    Part::Variable {
        key: variable.key().to_owned(),
    }
}

const fn sign(name: Operator) -> Part {
    Part::Operator { name }
}

const fn function(name: Function) -> Part {
    Part::Function { name }
}

/// What `rules` pay, written as a formula: what the screen starts from. It gives the amount of the rules to [`ROUNDING`].
pub fn rules_as_formula(kind: SettlementFormulaKind, rules: &EosRules) -> Vec<Part> {
    match kind {
        SettlementFormulaKind::Award => award(rules),
        SettlementFormulaKind::ResignationAward => {
            let policy = rules
                .awards
                .get(&TerminationType::Resignation)
                .copied()
                .unwrap_or(AwardPolicy::ResignationTiers);
            match policy {
                AwardPolicy::Full => award(rules),
                AwardPolicy::None => vec![number(0)],
                AwardPolicy::ResignationTiers => {
                    let mut parts = award(rules);
                    parts.push(sign(Operator::Times));
                    parts.extend(resignation_share(rules));
                    parts
                }
            }
        }
        SettlementFormulaKind::LeaveBalance => vec![
            word(Variable::LeaveWage),
            sign(Operator::DividedBy),
            number(rules.leave_days_per_month),
            sign(Operator::Times),
            word(Variable::LeaveDays),
        ],
        SettlementFormulaKind::Art77 => compensation(),
    }
}

/// AWARD_WAGE × (MIN(SERVICE_YEARS, 5) × 0.5 + MAX(SERVICE_YEARS − 5, 0) × 1)
fn award(rules: &EosRules) -> Vec<Part> {
    vec![
        word(Variable::AwardWage),
        sign(Operator::Times),
        Part::Open,
        function(Function::Min),
        Part::Open,
        word(Variable::ServiceYears),
        Part::Comma,
        number(rules.first_years),
        Part::Close,
        sign(Operator::Times),
        share(rules.first_rate_bp),
        sign(Operator::Plus),
        function(Function::Max),
        Part::Open,
        word(Variable::ServiceYears),
        sign(Operator::Minus),
        number(rules.first_years),
        Part::Comma,
        number(0),
        Part::Close,
        sign(Operator::Times),
        share(rules.after_rate_bp),
        Part::Close,
    ]
}

/// IF(SERVICE_YEARS ≥ 10, 1, IF(SERVICE_YEARS > 5, 2 ÷ 3, IF(SERVICE_YEARS ≥ 2, 1 ÷ 3, 0)))
fn resignation_share(rules: &EosRules) -> Vec<Part> {
    let fraction = |numerator: i64, denominator: i64| match numerator {
        0 => vec![number(0)],
        all if all == denominator => vec![number(1)],
        part => vec![number(part), sign(Operator::DividedBy), number(denominator)],
    };
    let Some((first, later)) = rules.resignation_tiers.split_first() else {
        return vec![number(0)];
    };
    let mut parts = Vec::new();
    for tier in later.iter().rev() {
        parts.extend([
            function(Function::If),
            Part::Open,
            word(Variable::ServiceYears),
            sign(if tier.exceeding {
                Operator::More
            } else {
                Operator::MoreOrEqual
            }),
            number(tier.min_years),
            Part::Comma,
        ]);
        parts.extend(fraction(tier.numerator, tier.denominator));
        parts.push(Part::Comma);
    }
    parts.extend(fraction(first.numerator, first.denominator));
    parts.extend(later.iter().map(|_| Part::Close));
    parts
}

/// MAX(FULL_PACKAGE × 2, IF(FIXED_TERM_CONTRACT, FULL_PACKAGE ÷ 30 × REMAINING_CONTRACT_DAYS,
/// FULL_PACKAGE ÷ 30 × 15 × SERVICE_YEARS))
fn compensation() -> Vec<Part> {
    let day = || {
        [
            word(Variable::FullPackage),
            sign(Operator::DividedBy),
            number(exit_lines::WAGE_DAYS_PER_MONTH),
            sign(Operator::Times),
        ]
    };
    let mut parts = vec![
        function(Function::Max),
        Part::Open,
        word(Variable::FullPackage),
        sign(Operator::Times),
        number(ART77_MINIMUM_MONTHS),
        Part::Comma,
        function(Function::If),
        Part::Open,
        word(Variable::FixedTermContract),
        Part::Comma,
    ];
    parts.extend(day());
    parts.extend([word(Variable::RemainingContractDays), Part::Comma]);
    parts.extend(day());
    parts.extend([
        number(ART77_DAYS_PER_YEAR),
        sign(Operator::Times),
        word(Variable::ServiceYears),
        Part::Close,
        Part::Close,
    ]);
    parts
}

#[cfg(test)]
mod tests {
    use payroll::formula::Vocabulary;

    use super::SettlementFormulaKind as Kind;
    use super::*;
    use crate::rules::{ResignationTier, WageComponent};

    fn read(kind: Kind, parts: &[Part]) -> Formula {
        let known = Vocabulary {
            variables: kind.variables(),
            items: BTreeMap::new(),
            own: String::new(),
        };
        Formula::read(parts, Limits::WHOLE, Some(&known)).unwrap()
    }

    /// Rules that give more than the law in every value they can.
    fn generous() -> EosRules {
        let tier = |min_years, numerator, denominator, exceeding| ResignationTier {
            min_years,
            numerator,
            denominator,
            exceeding,
        };
        EosRules {
            days_per_year: 360,
            first_years: 3,
            first_rate_bp: 7_525,
            after_rate_bp: 12_000,
            leave_days_per_month: 28,
            resignation_tiers: vec![
                tier(0, 1, 7, false),
                tier(1, 1, 2, true),
                tier(4, 3, 4, false),
                tier(8, 1, 1, false),
            ],
            ..default_rules()
        }
    }

    #[test]
    fn the_rules_written_as_a_formula_pay_what_the_rules_pay() {
        for rules in [default_rules(), generous()] {
            for kind in Kind::ALL {
                let formula = read(kind, &rules_as_formula(kind, &rules));
                for sample in samples(kind, rules.days_per_year) {
                    let case = Case::from(&sample);
                    let given =
                        amount(&formula, &case, &Items::new(), rules.days_per_year).unwrap();
                    let due = by_rules(kind, &rules, &case);
                    assert!(
                        (given - due).abs() <= ROUNDING,
                        "{kind:?} {sample:?}: {given} for {due}"
                    );
                }
                assert_eq!(compare(kind, &formula, &rules), Comparison::default());
            }
        }
    }

    #[test]
    fn the_law_written_as_a_formula_is_below_rules_that_give_more() {
        for kind in [Kind::Award, Kind::ResignationAward, Kind::LeaveBalance] {
            let formula = read(kind, &rules_as_formula(kind, &default_rules()));
            let found = compare(kind, &formula, &generous());
            assert_eq!(found.law, None, "{kind:?}");
            assert!(found.rules.is_some(), "{kind:?}");
        }
    }

    /// `parts` with the part at `at` replaced.
    fn with(mut parts: Vec<Part>, at: usize, part: Part) -> Vec<Part> {
        parts[at] = part;
        parts
    }

    #[test]
    fn every_value_below_the_law_is_found() {
        let law = default_rules();
        let of = |kind| rules_as_formula(kind, &law);
        let place = |parts: &[Part], wanted: &Part| parts.iter().position(|p| p == wanted).unwrap();
        let award = of(Kind::Award);
        let half = place(&award, &share(5_000));
        let two = place(&of(Kind::ResignationAward), &number(2));
        let leave = of(Kind::LeaveBalance);
        let basic = word(Variable::BasicSalary);
        let low = [
            (Kind::Award, with(award.clone(), half, share(4_999))),
            (Kind::Award, with(award.clone(), 0, basic.clone())),
            // Six years at half a month.
            (Kind::Award, {
                let parts = with(award.clone(), 7, number(6));
                let later = parts.iter().rposition(|p| *p == number(5)).unwrap();
                with(parts, later, number(6))
            }),
            // 2 ÷ 3 becomes 1 ÷ 3.
            (
                Kind::ResignationAward,
                with(of(Kind::ResignationAward), two, number(1)),
            ),
            (Kind::LeaveBalance, with(leave.clone(), 2, number(31))),
            (Kind::LeaveBalance, with(leave, 0, basic.clone())),
            (Kind::Art77, with(of(Kind::Art77), 4, number(1))),
            (Kind::Art77, vec![number(1_000_000)]),
        ];
        for (kind, parts) in low {
            let found = compare(kind, &read(kind, &parts), &law).law;
            let found = found.unwrap_or_else(|| panic!("{kind:?} {parts:?}"));
            assert!(found.formula.unwrap() < found.least);
        }
    }

    #[test]
    fn a_formula_that_cannot_be_worked_out_is_refused_with_its_case() {
        // Nobody has a whole year on his first day.
        let parts = [
            word(Variable::AwardWage),
            sign(Operator::DividedBy),
            function(Function::Floor),
            Part::Open,
            word(Variable::ServiceYears),
            Part::Close,
        ];
        let found = compare(Kind::Award, &read(Kind::Award, &parts), &default_rules());
        let first = found.law.unwrap();
        assert_eq!(first.formula, Err(LineProblem::DividedByZero));
        assert_eq!(first.sample.service_days, 1);
        // The rules stand in for it, which is no lower amount.
        assert!(found.rules.is_none_or(|low| low.formula.is_ok()));
    }

    /// The guard is no proof: between two cases it does not look.
    #[test]
    fn a_dip_between_two_cases_passes_here_and_is_low_for_the_person() {
        let law = default_rules();
        let at = |days| Part::Number {
            value: i64::to_string(&days),
        };
        // Nothing on day 1000 of the service, today's rules on every other.
        let mut parts = vec![
            function(Function::If),
            Part::Open,
            word(Variable::ServiceDays),
            sign(Operator::Equal),
            at(1_000),
            Part::Comma,
            number(0),
            Part::Comma,
        ];
        parts.extend(rules_as_formula(Kind::Award, &law));
        parts.push(Part::Close);
        let formula = read(Kind::Award, &parts);
        assert_eq!(compare(Kind::Award, &formula, &law), Comparison::default());
        let him = Case {
            wage: 1_000_000,
            basic: 600_000,
            service_days: 1_000,
            leave_exact: 0,
            term_days: None,
        };
        assert_eq!(amount(&formula, &him, &Items::new(), 365), Ok(0));
        // 1000 / 365 x half of 10,000.00
        let due = by_rules(Kind::Award, &law, &him);
        assert_eq!(due, 1_369_863);
        // So his settlement is where it is caught: he gets what the rules give, and both amounts are said.
        let stated = StatedFormula {
            version_id: Uuid::nil(),
            from: NaiveDate::MIN,
            parts,
            names: BTreeMap::new(),
        };
        let none = Items::new();
        let used = apply(Kind::Award, &stated, (&him, &none), 365, due);
        assert!(used.raised && used.problem.is_none());
        assert_eq!(used.amount, Some(Money::from_halalas(0)));
        assert_eq!(used.calculated, Money::from_halalas(due));
        let other = Case {
            service_days: 1_001,
            ..him
        };
        let due = by_rules(Kind::Award, &law, &other);
        assert!(!apply(Kind::Award, &stated, (&other, &none), 365, due).raised);
    }

    #[test]
    fn each_formula_knows_one_monthly_wage() {
        let wages = [
            Variable::AwardWage,
            Variable::LeaveWage,
            Variable::FullPackage,
        ];
        for kind in Kind::ALL {
            let known = kind.variables();
            let own: Vec<_> = wages.iter().filter(|w| known.contains(w)).collect();
            assert_eq!(own, [&kind.wage()]);
            assert_eq!(Kind::from_db(kind.db_value()), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.db_value());
        }
        // An old version may leave a part of the contract out of its wage. The case holds the wage as it is, and nothing is
        // taken from it twice.
        let old = EosRules {
            wage_components: vec![WageComponent::Basic],
            ..default_rules()
        };
        let case = Case {
            wage: 1_000_000,
            basic: 600_000,
            service_days: 365,
            leave_exact: 0,
            term_days: None,
        };
        assert_eq!(by_rules(Kind::Award, &old, &case), 500_000);
    }

    #[test]
    fn a_share_is_written_short() {
        for (points, text) in [
            (5_000, "0.5"),
            (10_000, "1"),
            (20_000, "2"),
            (0, "0"),
            (7_525, "0.7525"),
            (1, "0.0001"),
        ] {
            assert_eq!(share(points), Part::Number { value: text.into() });
        }
    }

    fn item(code: &str) -> Part {
        Part::Item {
            code: code.to_owned(),
        }
    }

    fn read_with(kind: Kind, items: &[&str], parts: &[Part]) -> Formula {
        let known = Vocabulary {
            variables: kind.variables(),
            items: items
                .iter()
                .map(|code| ((*code).to_owned(), true))
                .collect(),
            own: String::new(),
        };
        Formula::read(parts, Limits::WHOLE, Some(&known)).unwrap()
    }

    /// ML-1206: an allowance counts with the amount he has, and with nothing when he has none.
    #[test]
    fn an_allowance_counts_what_he_has_of_it() {
        // (LEAVE_WAGE + PHONE) ÷ 30 × LEAVE_DAYS
        let parts = [
            Part::Open,
            word(Variable::LeaveWage),
            sign(Operator::Plus),
            item("PHONE"),
            Part::Close,
            sign(Operator::DividedBy),
            number(30),
            sign(Operator::Times),
            word(Variable::LeaveDays),
        ];
        let formula = read_with(Kind::LeaveBalance, &["PHONE"], &parts);
        let him = Case {
            wage: 900_000,
            basic: 600_000,
            service_days: 400,
            leave_exact: 10 * LEAVE_EXACT_PER_DAY,
            term_days: None,
        };
        let of = |items: Items| amount(&formula, &him, &items, 365);
        assert_eq!(of(Items::from([("PHONE".into(), 30_000)])), Ok(310_000));
        assert_eq!(of(Items::new()), Ok(300_000));
        assert_eq!(of(Items::from([("FOOD".into(), 30_000)])), Ok(300_000));
        let law = default_rules();
        assert_eq!(
            compare(Kind::LeaveBalance, &formula, &law),
            Comparison::default()
        );
    }

    /// The floor of the law stays: it is tried with somebody who has none of the allowances, and with somebody who has one.
    #[test]
    fn a_formula_of_allowances_is_held_against_the_law() {
        let law = default_rules();
        let all = ["FOOD", "HOUSING", "OTHER", "PHONE", "TRANSPORT"];
        let sum = |first: Part, then: Operator, codes: &[&str]| {
            let mut parts = vec![Part::Open, first];
            for code in codes {
                parts.extend([sign(then), item(code)]);
            }
            parts.extend([
                Part::Close,
                sign(Operator::DividedBy),
                number(30),
                sign(Operator::Times),
                word(Variable::LeaveDays),
            ]);
            parts
        };
        let found = |parts: &[Part]| {
            let formula = read_with(Kind::LeaveBalance, &all, parts);
            compare(Kind::LeaveBalance, &formula, &law).law
        };
        // Named one by one, an allowance that is not named is left out: too low for who has that one.
        let named = sum(word(Variable::BasicSalary), Operator::Plus, &all);
        let low = found(&named).unwrap();
        assert!(low.sample.allowances.is_empty());
        // Taken off the wage: found for each of them alone, and only with somebody who has it.
        for code in all {
            let less = sum(word(Variable::LeaveWage), Operator::Minus, &[code]);
            let low = found(&less).unwrap();
            let [one] = &low.sample.allowances[..] else {
                panic!("one allowance: {low:?}");
            };
            assert_eq!(one.code, code);
            assert!(low.formula.unwrap() < low.least);
        }
        let less = sum(word(Variable::LeaveWage), Operator::Minus, &all);
        assert!(found(&less).is_some());
        // Nobody divides by an allowance he may not have.
        let divided = [
            word(Variable::LeaveWage),
            sign(Operator::Times),
            word(Variable::LeaveDays),
            sign(Operator::DividedBy),
            item("FOOD"),
        ];
        assert_eq!(
            found(&divided).unwrap().formula,
            Err(LineProblem::DividedByZero)
        );
    }

    /// Of many allowances every one has its turn with every wage that has a part beside the basic salary.
    #[test]
    fn every_allowance_has_its_turn() {
        let codes: Vec<String> = (0..50).map(|n| format!("PAY_{n}")).collect();
        let named: Vec<&str> = codes.iter().map(String::as_str).collect();
        for kind in Kind::ALL {
            let mut seen = std::collections::BTreeSet::new();
            for (at, sample) in samples(kind, 365).enumerate() {
                assert!(with_one_of(&[], at, &sample).is_none());
                if let Some(with) = with_one_of(&named, at, &sample) {
                    seen.insert(with.allowances[0].code.clone());
                }
            }
            assert_eq!(seen.len(), named.len(), "{kind:?}");
        }
    }
}
