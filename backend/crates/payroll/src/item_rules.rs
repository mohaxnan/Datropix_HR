//! The formulas a run is calculated with (T-0280 S3a, ADR-0018 with amendment 1): which ones, and what they give for one
//! person in one month.
//!
//! **Which.** A run that was not sent takes what is in force for its pay group when it is calculated ([`in_force`]: the group's
//! own setting, else the company's) and keeps it on the run (`payroll_runs.item_rules`). A run that was sent, and one that was
//! ever locked, is read with what it kept, also by a correction of one of its payslips later.
//!
//! **What an allowance with a formula pays.** Whoever has the allowance is paid the result; who does not have it gets nothing.
//! `DAYS_IN_MONTH` and `WORKING_DAYS` are what every fixed allowance of this month is divided by and multiplied with, so
//! `FIXED_AMOUNT / DAYS_IN_MONTH * WORKING_DAYS` is to the halala what the allowance pays without a formula. Another allowance
//! in the formula is its full monthly amount, or its own result when it has a formula; 0 when this person does not have it.
//!
//! **Housing** is an amount of the contract, so its formula never pays less than the contract gives for the same days: a lower
//! result is raised to it, and the line says so ([`LineFormula::raised_to`]). Social insurance counts the
//! contract's amount, not the result. The end of service counts the result for a full month ([`crate::full_month`]); until it
//! reads that (T-0280 S4a) it still takes the contract's amount, a known gap (ADR-0018, amendment 2).
//!
//! **The full wage.** The same formula for a full month. Absence, overtime, unpaid leave and the limits of the law go on
//! measuring the full wage, so they follow the wage the formula really gives.
//!
//! **A month worked in part.** A formula can pay less for a day of it than in a full month, or nothing. A day or a minute that
//! is taken off such a month then costs no more of the allowance than a paid day gives ([`EmployeeMonth::days_wage`]).
//! Overtime and days added by hand keep the full wage. This is about the allowance only: where a day costs 1/30 of the month
//! and the month is paid by calendar days, all days of a month of 31 cost more than its wage, with or without a formula.
//!
//! **Stopped.** When the formula cannot be worked out for a person, or gives less than zero, he gets no line of it but a named
//! problem ([`FormulaStop`]), and the run cannot be sent ([`crate::sending`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use uuid::Uuid;

use crate::calc::{ByFormula, EmployeeMonth, HOUSING, mul_div};
use crate::components::{MAX_AMOUNT, READY_ALLOWANCES};
use crate::entry_names::label;
use crate::formula::exact::Rounding;
use crate::formula::{
    Exact, Formula, Function, ItemName, Limits, LineProblem, Operator, Part, Sentence, TextValue,
    Value, Values, Variable, order_of, sentence, work_out_line,
};
use crate::payslips::PayComponentName;
use crate::query_failed;

/// Warning of a payslip with a [`FormulaStop`], and the code of what stops the run.
pub(crate) const FORMULA_STOPPED: &str = "FORMULA_STOPPED";
/// What an item is called that a kept formula names and the company deleted since.
const DELETED_ITEM: (&str, &str) = ("بند محذوف", "Deleted item");

/// How a line came about: the rule and the values used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LineFormula {
    pub sentence: Sentence,
    /// Each value once, in the order of the formula.
    pub values: Vec<LineFormulaValue>,
    /// Halalas. Only with housing, when the formula gives less than the contract does for the days of this month: what the
    /// contract gives, which is the amount of the line. Not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised_to: Option<i64>,
}

/// A value a formula was worked out with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LineFormulaValue {
    pub name_ar: String,
    pub name_en: String,
    /// Money in riyals, days, hours, or a word (WORKING). At most six decimals, for reading.
    pub value: String,
}

/// An allowance whose formula could not be worked out for this person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FormulaStop {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub problem: LineProblem,
    /// The problem in words.
    pub text_ar: String,
    pub text_en: String,
}

/// The formulas of one run in the order they are worked out.
#[derive(Debug, Clone, Default)]
pub(crate) struct RunRules {
    formulas: Vec<(String, Formula)>,
}

/// Code → parts of the allowances that have a formula.
pub(crate) type Stored = BTreeMap<String, Vec<Part>>;

impl RunRules {
    pub(crate) fn of(stored: Stored) -> Result<Self, AppError> {
        // Checked when they were saved; one that does not read any more is an error, never a fixed amount in silence.
        let mut formulas: BTreeMap<String, Formula> = stored
            .into_iter()
            .map(|(code, parts)| {
                let formula = Formula::read(&parts, Limits::WHOLE, None).map_err(|problems| {
                    tracing::error!(item = %code, problems = problems.len(), "a stored pay formula does not read");
                    AppError::internal()
                })?;
                Ok((code, formula))
            })
            .collect::<Result<_, AppError>>()?;
        let order = order_of(&uses(
            formulas.iter().map(|(code, f)| (code.as_str(), f.parts())),
        ))
        .map_err(|_| {
            tracing::error!("stored pay formulas form a circle");
            AppError::internal()
        })?;
        Ok(RunRules {
            formulas: order
                .into_iter()
                .filter_map(|code| formulas.remove_entry(&code))
                .collect(),
        })
    }

    /// As it is kept on the run. None when there is no formula.
    pub(crate) fn as_json(&self) -> Result<Option<Json>, AppError> {
        if self.formulas.is_empty() {
            return Ok(None);
        }
        let stored: BTreeMap<&str, &[Part]> = self
            .formulas
            .iter()
            .map(|(code, formula)| (code.as_str(), formula.parts()))
            .collect();
        serde_json::to_value(stored)
            .map(Some)
            .map_err(|_| AppError::internal())
    }

    /// With the sentence of each formula, built once for everybody in the run. An item that was deleted since gets a name
    /// that says so: nobody is shown a code.
    pub(crate) fn in_words(&self, mut names: BTreeMap<String, ItemName>) -> SpokenRules<'_> {
        for (code, formula) in &self.formulas {
            for code in formula.items().into_iter().chain([code.as_str()]) {
                if !names.contains_key(code) {
                    names.insert(code.to_owned(), both(DELETED_ITEM));
                }
            }
        }
        let sentences = self
            .formulas
            .iter()
            .map(|(code, formula)| sentence(formula.parts(), code, &names))
            .collect();
        SpokenRules {
            rules: self,
            sentences,
            names,
        }
    }
}

/// [`RunRules`] with their words.
pub(crate) struct SpokenRules<'a> {
    rules: &'a RunRules,
    /// As `rules.formulas`.
    sentences: Vec<Sentence>,
    names: BTreeMap<String, ItemName>,
}

impl SpokenRules<'_> {
    /// Works out the allowances of `month` that have a formula, and answers what could not be.
    pub(crate) fn apply(&self, month: &mut EmployeeMonth) -> Vec<FormulaStop> {
        let names = &self.names;
        let mut stops = Vec::new();
        if self.rules.formulas.is_empty() {
            return stops;
        }
        // The amounts entered for him, before any formula. Two rows of one code are one allowance.
        let mut entered: BTreeMap<String, i64> = BTreeMap::new();
        for (code, amount) in &month.recurring {
            *entered.entry(code.clone()).or_default() += amount;
        }
        if month.housing > 0 {
            entered.insert(HOUSING.to_owned(), month.housing);
        }
        let (paid_days, of_days) = month.paid_share();
        let mut this_month = Worked::new(month, &entered, paid_days, of_days);
        let mut full_month = Worked::new(month, &entered, of_days, of_days);
        // What the full wage has more than a day of this month is priced from.
        let mut not_in_days = 0;
        for ((code, formula), words) in self.rules.formulas.iter().zip(&self.sentences) {
            let Some(amount) = entered.get(code).copied() else {
                // Nobody gets an allowance from a formula alone.
                for worked in [&mut this_month, &mut full_month] {
                    worked.values.items.insert(code.clone(), Exact::ZERO);
                }
                continue;
            };
            let now = this_month.work_out(code, formula, amount);
            let full = full_month.work_out(code, formula, amount);
            let (pays, wage) = match (now, full) {
                (Ok(now), Ok(full)) => {
                    let (now_pays, values, raised) = if paid_days > 0 {
                        not_in_days += above_its_days(&full, &now, paid_days, of_days);
                        (now.halalas, now.used, now.raised)
                    } else {
                        (0, Vec::new(), false)
                    };
                    let pays = ByFormula::Pays {
                        now: now_pays,
                        full: full.halalas,
                        rule: LineFormula {
                            sentence: words.clone(),
                            values: shown(values, names),
                            raised_to: raised.then_some(now_pays),
                        },
                    };
                    (pays, full.halalas)
                }
                (Err(problem), _) | (_, Err(problem)) => {
                    let name = name_of(code, names);
                    let (text_ar, text_en) = problem.texts();
                    stops.push(FormulaStop {
                        code: code.clone(),
                        name_ar: name.ar,
                        name_en: name.en,
                        problem,
                        text_ar: text_ar.to_owned(),
                        text_en: text_en.to_owned(),
                    });
                    (ByFormula::Stopped, amount)
                }
            };
            // In its place, so that the lines keep their order.
            let mut first = true;
            month.recurring.retain_mut(|(other, amount)| {
                if other != code {
                    return true;
                }
                *amount = wage;
                std::mem::take(&mut first)
            });
            month.by_formula.insert(code.clone(), pays);
        }
        if not_in_days > 0 {
            month.days_wage = Some(month.monthly_wage() - not_in_days);
        }
        stops
    }
}

/// By how many halalas `full`, the result for a full month, is more than a month of days like the paid ones would give:
/// `paid_days` of `of_days` gave `now`. 0 for a formula that only takes the share of the days, and in every full month.
fn above_its_days(full: &Amount, now: &Amount, paid_days: i64, of_days: i64) -> i64 {
    let month = Exact::new(i128::from(of_days), i128::from(paid_days))
        .and_then(|months| now.exact.times(months));
    if month == Some(full.exact) {
        return 0;
    }
    let halalas = month
        .and_then(|month| month.times(Exact::whole(100))?.rounded(0, Rounding::Down))
        .and_then(Exact::to_whole)
        // Too long a fraction to be exact: from the rounded amount.
        .unwrap_or_else(|| {
            let all = i128::from(now.halalas) * i128::from(of_days) / i128::from(paid_days.max(1));
            i64::try_from(all).unwrap_or(i64::MAX)
        });
    (full.halalas - halalas).max(0)
}

/// What each item with a formula names.
pub(crate) fn uses<'a>(
    formulas: impl Iterator<Item = (&'a str, &'a [Part])>,
) -> BTreeMap<String, BTreeSet<String>> {
    formulas
        .map(|(code, parts)| {
            let items = parts.iter().filter_map(|part| match part {
                Part::Item { code } => Some(code.clone()),
                _ => None,
            });
            (code.to_owned(), items.collect())
        })
        .collect()
}

/// One way to read the month: as it is, or as a full one.
struct Worked {
    values: Values,
    /// Days paid, of how many.
    share: (i64, i64),
    stopped: BTreeSet<String>,
}

/// A name of the formula and its value.
type Used = (Part, String);

/// What a formula gives for one person.
struct Amount {
    exact: Exact,
    /// Rounded once.
    halalas: i64,
    used: Vec<Used>,
    /// The contract gives more, and that is the amount.
    raised: bool,
}

impl Worked {
    fn new(
        month: &EmployeeMonth,
        entered: &BTreeMap<String, i64>,
        working_days: i64,
        days_in_month: i64,
    ) -> Self {
        let number = |number: i64| Value::Number(Exact::whole(number));
        // A contract without hours or days counts as one, as in every other line (`calc::day_minutes`).
        let hours_in_day = Exact::new(
            i128::from(month.weekly_hours.max(1)),
            i128::from(month.work_days_per_week.max(1)),
        )
        .unwrap_or(Exact::ZERO);
        let variables = BTreeMap::from([
            (Variable::DaysInMonth, number(days_in_month)),
            (Variable::WorkingDays, number(working_days)),
            // True for every run there is: no leave is paid ahead yet (T-0205 brings the real values). Annual leave taken in
            // the month is in WORKING_DAYS.
            (Variable::VacationDays, number(0)),
            (Variable::DaysType, Value::Text(TextValue::Working)),
            (Variable::HoursInDay, Value::Number(hours_in_day)),
            (
                Variable::BasicSalary,
                Value::Number(Exact::from_halalas(month.basic)),
            ),
        ]);
        let mut items: BTreeMap<String, Exact> = entered
            .iter()
            .map(|(code, amount)| (code.clone(), Exact::from_halalas(*amount)))
            .collect();
        items.insert(HOUSING.to_owned(), Exact::from_halalas(month.housing));
        items.insert("OTHER".to_owned(), Exact::from_halalas(month.other));
        Worked {
            values: Values { variables, items },
            share: (working_days, days_in_month),
            stopped: BTreeSet::new(),
        }
    }

    /// What `code` pays and the values used. Afterwards its name means the result.
    fn work_out(
        &mut self,
        code: &str,
        formula: &Formula,
        entered: i64,
    ) -> Result<Amount, LineProblem> {
        let named = formula.items();
        let own = Exact::from_halalas(entered);
        self.values
            .variables
            .insert(Variable::FixedAmount, Value::Number(own));
        for item in &named {
            // An allowance he does not have.
            self.values
                .items
                .entry((*item).to_owned())
                .or_insert(Exact::ZERO);
        }
        let worked = if named
            .iter()
            .any(|item| *item != code && self.stopped.contains(*item))
        {
            Err(LineProblem::UsesStoppedItem)
        } else {
            work_out_line(formula, &self.values).and_then(|(exact, halalas)| {
                if halalas > MAX_AMOUNT {
                    Err(LineProblem::AboveMaximum)
                } else {
                    Ok((exact, halalas))
                }
            })
        };
        match worked {
            Ok((exact, halalas)) => {
                let used = self.used(formula);
                let least = if code == HOUSING {
                    self.by_days(entered)
                } else {
                    None
                };
                let (exact, halalas, raised) = match least {
                    Some((least, in_halalas)) if in_halalas > halalas => (least, in_halalas, true),
                    _ => (exact, halalas, false),
                };
                self.values.items.insert(code.to_owned(), exact);
                Ok(Amount {
                    exact,
                    halalas,
                    used,
                    raised,
                })
            }
            Err(problem) => {
                self.stopped.insert(code.to_owned());
                Err(problem)
            }
        }
    }

    /// What a fixed monthly amount gives for the days paid: exact, and rounded as [`crate::calc`] does.
    fn by_days(&self, amount: i64) -> Option<(Exact, i64)> {
        let (paid, of) = self.share;
        let exact = Exact::new(i128::from(amount) * i128::from(paid), i128::from(of) * 100)?;
        let halalas = mul_div(i128::from(amount), i128::from(paid), i128::from(of));
        Some((exact, halalas))
    }

    fn used(&self, formula: &Formula) -> Vec<Used> {
        let mut used: Vec<Used> = Vec::new();
        for part in formula.parts() {
            let value = match part {
                Part::Item { code } => self.values.items.get(code).map(|value| value.shown()),
                Part::Variable { key } => Variable::from_key(key)
                    .and_then(|variable| self.values.variables.get(&variable))
                    .map(|value| match value {
                        Value::Number(number) => number.shown(),
                        Value::Text(text) => text.key().to_owned(),
                        Value::Condition(condition) => condition.to_string(),
                    }),
                _ => None,
            };
            if let Some(value) = value
                && used.iter().all(|(known, _)| known != part)
            {
                used.push((part.clone(), value));
            }
        }
        used
    }
}

fn shown(values: Vec<Used>, names: &BTreeMap<String, ItemName>) -> Vec<LineFormulaValue> {
    values
        .into_iter()
        .map(|(part, value)| {
            let name = match &part {
                Part::Item { code } => name_of(code, names),
                Part::Variable { key } => {
                    Variable::from_key(key).map_or_else(|| same(key), |v| both(v.names()))
                }
                _ => same(""),
            };
            LineFormulaValue {
                name_ar: name.ar,
                name_en: name.en,
                value,
            }
        })
        .collect()
}

fn both((ar, en): (&str, &str)) -> ItemName {
    ItemName {
        ar: ar.to_owned(),
        en: en.to_owned(),
    }
}

fn same(text: &str) -> ItemName {
    both((text, text))
}

fn name_of(code: &str, names: &BTreeMap<String, ItemName>) -> ItemName {
    names.get(code).cloned().unwrap_or_else(|| same(code))
}

/// The names of every allowance a formula can name: the company's list, the ready ones it did not touch, the contract's own.
pub(crate) fn names_of(list: &HashMap<String, PayComponentName>) -> BTreeMap<String, ItemName> {
    let contract = [HOUSING, "OTHER"]
        .into_iter()
        .filter_map(|code| label(code).map(|names| (code.to_owned(), both(names))));
    let ready = READY_ALLOWANCES
        .iter()
        .map(|ready| (ready.code.to_owned(), both((ready.name_ar, ready.name_en))));
    let own = list
        .iter()
        .map(|(code, name)| (code.clone(), both((&name.name_ar, &name.name_en))));
    contract.chain(ready).chain(own).collect()
}

// --- which formulas ------------------------------------------------------------------------------

/// What the company and the groups state about the way allowances are worked out: (group or None, code) → the formula, or
/// None for a fixed amount.
pub(crate) type StatedFormulas = BTreeMap<(Option<Uuid>, String), Option<Vec<Part>>>;

pub(crate) async fn stated(tx: &mut TenantTx) -> Result<StatedFormulas, AppError> {
    let rows: Vec<(Option<Uuid>, String, Option<Json>)> = sqlx::query_as(
        "SELECT pay_group_id, item_code, formula FROM payroll_item_settings \
         WHERE tenant_id = $1 AND item_kind = 'ALLOWANCE' AND calculation IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the formulas of pay items"))?;
    rows.into_iter()
        .map(|(group, code, formula)| {
            let parts = formula
                .map(serde_json::from_value)
                .transpose()
                .map_err(|_| AppError::internal())?;
            Ok(((group, code), parts))
        })
        .collect()
}

/// How the salary and housing are worked out as long as nobody states anything else: the monthly amount by the days of the
/// month in service, or by the days of a leave that is paid ahead. It is what [`crate::calc`] does with them, put in words: a
/// run does not work it out again ([`in_force`]), so it pays and shows what it did before these words existed.
pub(crate) fn built_in(code: &str) -> Option<Vec<Part>> {
    let amount = match code {
        "BASIC" => Variable::BasicSalary,
        HOUSING => Variable::FixedAmount,
        _ => return None,
    };
    let var = |variable: Variable| Part::Variable {
        key: variable.key().to_owned(),
    };
    let op = |name| Part::Operator { name };
    Some(vec![
        Part::Open,
        var(amount),
        op(Operator::DividedBy),
        var(Variable::DaysInMonth),
        Part::Close,
        op(Operator::Times),
        Part::Function { name: Function::If },
        Part::Open,
        var(Variable::DaysType),
        op(Operator::Equal),
        Part::Text {
            value: TextValue::Vacation.key().to_owned(),
        },
        Part::Comma,
        var(Variable::VacationDays),
        Part::Comma,
        var(Variable::WorkingDays),
        Part::Close,
    ])
}

/// The formulas in force for one pay group (None: for the company, where no group states its own).
pub(crate) fn in_force(stated: &StatedFormulas, pay_group_id: Option<Uuid>) -> Stored {
    let of = |scope: Option<Uuid>| {
        stated
            .iter()
            .filter(move |((group, _), _)| *group == scope)
            .map(|((_, code), formula)| (code.clone(), formula.clone()))
    };
    let mut found: BTreeMap<String, Option<Vec<Part>>> = of(None).collect();
    if pay_group_id.is_some() {
        found.extend(of(pay_group_id));
    }
    found
        .into_iter()
        .filter_map(|(code, formula)| formula.map(|formula| (code, formula)))
        // Somebody saved the one that is built in: still what the calculation does itself.
        .filter(|(code, formula)| built_in(code).as_ref() != Some(formula))
        .collect()
}

/// The formulas of a run. `kept`: those it was last calculated with.
pub(crate) async fn of_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    pay_group_id: Uuid,
    kept: bool,
) -> Result<RunRules, AppError> {
    let stored = if kept {
        let rules: Option<Json> = sqlx::query_scalar(
            "SELECT item_rules FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read the formulas of a run"))?;
        rules
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| AppError::internal())?
            .unwrap_or_default()
    } else {
        in_force(&stated(tx).await?, Some(pay_group_id))
    };
    RunRules::of(stored)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::calc::{
        AttendanceMinutes, Calculated, DayRules, LEGAL_OVERTIME_PREMIUM_BP, LateRule, LineKind,
        PayLine, Proration, SickReduction, calculate,
    };

    fn var(variable: Variable) -> Part {
        Part::Variable {
            key: variable.key().to_owned(),
        }
    }

    fn op(name: Operator) -> Part {
        Part::Operator { name }
    }

    /// FIXED_AMOUNT / DAYS_IN_MONTH * WORKING_DAYS.
    fn as_without_a_formula() -> Vec<Part> {
        vec![
            var(Variable::FixedAmount),
            op(Operator::DividedBy),
            var(Variable::DaysInMonth),
            op(Operator::Times),
            var(Variable::WorkingDays),
        ]
    }

    fn month(days: i64, employed: i64, before: i64, rules: DayRules) -> EmployeeMonth {
        EmployeeMonth {
            days_in_period: days,
            employed_days: employed,
            days_before_joining: before,
            basic: 733_337,
            housing: 183_334,
            other: 20_001,
            recurring: vec![("TRANSPORT".into(), 61_111), ("PHONE".into(), 9_999)],
            by_formula: BTreeMap::new(),
            days_wage: None,
            weekly_hours: 48,
            work_days_per_week: 6,
            absent_days: 2,
            late_minutes: 35,
            unpaid_leave_days: 1,
            days_x100: None,
            sick_reduced: vec![],
            overtime_minutes: 95,
            days_added: 1,
            days_deducted: 1,
            additions: vec![],
            deductions: vec![],
            gosi: None,
            late_rule: LateRule::default(),
            overtime_day: Default::default(),
            overtime_premium_bp: LEGAL_OVERTIME_PREMIUM_BP,
            minutes: AttendanceMinutes::default(),
            rules,
        }
    }

    fn rules(of: &[(&str, Vec<Part>)]) -> RunRules {
        let stored = of
            .iter()
            .map(|(code, parts)| ((*code).to_owned(), parts.clone()))
            .collect();
        RunRules::of(stored).unwrap()
    }

    fn without_rule(lines: Vec<PayLine>) -> Vec<PayLine> {
        lines
            .into_iter()
            .map(|line| PayLine {
                formula: None,
                ..line
            })
            .collect()
    }

    /// Every length of a month, every joining day, with absence, overtime, unpaid leave and days by hand: to the halala.
    #[test]
    fn the_formula_of_a_fixed_amount_pays_the_fixed_amount() {
        let both = rules(&[
            ("TRANSPORT", as_without_a_formula()),
            ("PHONE", as_without_a_formula()),
        ]);
        let prorations = [
            Proration::CalendarDays,
            Proration::DayBasis,
            Proration::DaysBeforeJoining,
        ];
        for (proration, days) in prorations
            .into_iter()
            .flat_map(|p| (28..=31).map(move |d| (p, d)))
        {
            for before in 0..days {
                let rules = DayRules {
                    proration,
                    ..DayRules::default()
                };
                let plain = month(days, days - before, before, rules);
                let mut by_rule = plain.clone();
                assert!(
                    both.in_words(BTreeMap::new())
                        .apply(&mut by_rule)
                        .is_empty()
                );
                let (plain, by_rule) = (calculate(&plain), calculate(&by_rule));
                assert!(by_rule.lines.iter().any(|line| line.formula.is_some()));
                assert_eq!(without_rule(by_rule.lines), plain.lines);
                assert_eq!(by_rule.net, plain.net, "{proration:?} {days} {before}");
            }
        }
    }

    fn number(value: &str) -> Part {
        Part::Number {
            value: value.to_owned(),
        }
    }

    /// IF(WORKING_DAYS < DAYS_IN_MONTH, 0, FIXED_AMOUNT): nothing in a month worked in part.
    fn only_in_a_full_month() -> Vec<Part> {
        vec![
            Part::Function { name: Function::If },
            Part::Open,
            var(Variable::WorkingDays),
            op(Operator::Less),
            var(Variable::DaysInMonth),
            Part::Comma,
            number("0"),
            Part::Comma,
            var(Variable::FixedAmount),
            Part::Close,
        ]
    }

    /// Every way a month is worked in part, with absence, leave and overtime: the formula that says the same as the contract
    /// pays the same, and one that gives less pays the contract's share. Social insurance does not move with either.
    #[test]
    fn housing_never_pays_less_than_the_contract_gives_for_the_days() {
        let gosi = crate::calc::GosiTerms {
            employee_rate_bp: 975,
            employer_rate_bp: 1_175,
            min_wage: 150_000,
            max_wage: 4_500_000,
        };
        for proration in [
            Proration::CalendarDays,
            Proration::DayBasis,
            Proration::DaysBeforeJoining,
        ] {
            for (days, before) in (28..=31).flat_map(|d| (0..d).map(move |b| (d, b))) {
                let day_rules = DayRules {
                    proration,
                    ..DayRules::default()
                };
                let plain = EmployeeMonth {
                    gosi: Some(gosi),
                    ..month(days, days - before, before, day_rules)
                };
                let without = calculate(&plain);
                let (paid, of) = plain.paid_share();
                for (rule, raised) in [
                    (as_without_a_formula(), false),
                    (vec![number("0")], true),
                    (only_in_a_full_month(), paid < of),
                ] {
                    let rules = rules(&[(HOUSING, rule)]);
                    let mut by_rule = plain.clone();
                    assert!(
                        rules
                            .in_words(BTreeMap::new())
                            .apply(&mut by_rule)
                            .is_empty()
                    );
                    let found = calculate(&by_rule);
                    let housing = found.lines.iter().find(|line| line.code == HOUSING);
                    let said = housing.map(|line| line.formula.clone().unwrap().raised_to);
                    let owed = amount(&without, HOUSING);
                    let expected = (paid > 0).then(|| raised.then_some(owed));
                    assert_eq!(said, expected, "{proration:?} {days} {before}");
                    assert_eq!(without_rule(found.lines), without.lines);
                    assert_eq!(found.insurable_wage, without.insurable_wage);
                }
            }
        }
    }

    /// The built-in formulas of the salary and of housing say what is paid: worked out as a formula, each gives the line of the
    /// calculation to the halala, whatever the month. In a run they are not worked out at all.
    #[test]
    fn the_built_in_formulas_say_what_the_calculation_pays() {
        for proration in [
            Proration::CalendarDays,
            Proration::DayBasis,
            Proration::DaysBeforeJoining,
        ] {
            for (days, before) in (28..=31).flat_map(|d| (0..d).map(move |b| (d, b))) {
                let plain = month(
                    days,
                    days - before,
                    before,
                    DayRules {
                        proration,
                        ..DayRules::default()
                    },
                );
                let rules = rules(&[
                    (HOUSING, built_in(HOUSING).unwrap()),
                    ("TRANSPORT", built_in("BASIC").unwrap()),
                ]);
                let mut by_rule = plain.clone();
                let stops = rules.in_words(BTreeMap::new()).apply(&mut by_rule);
                assert!(stops.is_empty());
                let (without, found) = (calculate(&plain), calculate(&by_rule));
                assert_eq!(amount(&found, HOUSING), amount(&without, HOUSING));
                assert_eq!(amount(&found, "TRANSPORT"), amount(&without, "BASIC"));
            }
        }
        let saved = |code: &str| ((None, code.to_owned()), built_in(code));
        assert!(in_force(&BTreeMap::from([saved(HOUSING)]), None).is_empty());
        assert_eq!(built_in("OTHER"), None);
    }

    #[test]
    fn more_housing_raises_the_full_wage_and_not_the_insured_one() {
        let plain = EmployeeMonth {
            housing: 150_000,
            gosi: Some(crate::calc::GosiTerms {
                employee_rate_bp: 1_000,
                employer_rate_bp: 1_000,
                min_wage: 150_000,
                max_wage: 4_500_000,
            }),
            absent_days: 3,
            recurring: vec![("TRANSPORT".into(), 60_000)],
            ..month(30, 30, 0, DayRules::default())
        };
        // Housing twice the contract's; transport a tenth of what housing then is.
        let named = Part::Item {
            code: HOUSING.to_owned(),
        };
        let rules = rules(&[
            (
                HOUSING,
                vec![var(Variable::FixedAmount), op(Operator::Times), number("2")],
            ),
            ("TRANSPORT", vec![named, op(Operator::Times), number("0.1")]),
        ]);
        let mut by_rule = plain.clone();
        assert!(
            rules
                .in_words(BTreeMap::new())
                .apply(&mut by_rule)
                .is_empty()
        );
        let found = calculate(&by_rule);
        assert_eq!(amount(&found, HOUSING), 300_000);
        assert_eq!(amount(&found, "TRANSPORT"), 30_000);
        assert_eq!(
            by_rule.monthly_wage(),
            plain.monthly_wage() + 150_000 - 30_000
        );
        let without = calculate(&plain);
        assert_eq!(found.insurable_wage, without.insurable_wage);
        for code in ["GOSI_EMPLOYEE", "GOSI_EMPLOYER"] {
            assert_eq!(amount(&found, code), amount(&without, code));
        }
    }

    /// Who has no housing in his contract gets none from the formula; one that stops pays nothing and keeps the wage.
    #[test]
    fn housing_without_an_amount_and_housing_that_stops() {
        let rules_of = |rule| rules(&[(HOUSING, rule)]);
        let mut none = joined_on_the_21st();
        let stops = rules_of(vec![number("500")])
            .in_words(BTreeMap::new())
            .apply(&mut none);
        assert!(stops.is_empty() && none.by_formula.is_empty());
        assert_eq!(none.monthly_wage(), joined_on_the_21st().monthly_wage());

        let mut stopped = month(30, 30, 0, DayRules::default());
        let wage = stopped.monthly_wage();
        let below = vec![number("1"), op(Operator::Minus), number("2")];
        let stops = rules_of(below)
            .in_words(BTreeMap::new())
            .apply(&mut stopped);
        assert_eq!(stops[0].problem, LineProblem::BelowZero);
        assert_eq!(stopped.monthly_wage(), wage);
        assert_eq!(amount(&calculate(&stopped), HOUSING), 0);
    }

    fn paid(month: &EmployeeMonth, rule: Option<Vec<Part>>) -> Calculated {
        let mut month = month.clone();
        if let Some(rule) = rule {
            let rules = rules(&[("TRANSPORT", rule)]);
            assert!(rules.in_words(BTreeMap::new()).apply(&mut month).is_empty());
        }
        calculate(&month)
    }

    fn amount(of: &Calculated, code: &str) -> i64 {
        let line = of.lines.iter().find(|line| line.code == code);
        line.map_or(0, |line| line.amount)
    }

    /// Basic 6 000 and transport 600, joined on the 21st of a month of 30 days: ten days of basic are 2 000.
    fn joined_on_the_21st() -> EmployeeMonth {
        EmployeeMonth {
            basic: 600_000,
            housing: 0,
            other: 0,
            recurring: vec![("TRANSPORT".into(), 60_000)],
            absent_days: 0,
            late_minutes: 0,
            unpaid_leave_days: 0,
            overtime_minutes: 0,
            days_added: 0,
            days_deducted: 0,
            ..month(30, 10, 20, DayRules::default())
        }
    }

    /// Review of #999, B2: an unpaid day took an allowance that the month did not pay.
    #[test]
    fn a_day_of_a_part_month_costs_no_more_than_it_gives() {
        let rule = || Some(only_in_a_full_month());
        for (days, costs, net) in [(5, 100_000, 100_000), (10, 200_000, 0)] {
            let month = EmployeeMonth {
                absent_days: days,
                ..joined_on_the_21st()
            };
            let found = paid(&month, rule());
            assert_eq!((found.gross, amount(&found, "ABSENCE")), (200_000, costs));
            assert_eq!(found.net, net);
            // Without a formula the allowance is paid and taken by the day.
            assert_eq!(paid(&month, None).net, net * 11 / 10);
        }
        // Every way a day or a minute is taken off follows; an added day and the overtime hour keep the full wage.
        let month = EmployeeMonth {
            unpaid_leave_days: 1,
            sick_reduced: vec![SickReduction {
                days: 2,
                deducted_bp: 2_500,
            }],
            late_minutes: 480,
            late_rule: LateRule {
                by_minute: true,
                allowance_minutes: 0,
            },
            minutes: AttendanceMinutes {
                early_leave: 480,
                short: 480,
            },
            days_added: 1,
            days_deducted: 1,
            overtime_minutes: 60,
            ..joined_on_the_21st()
        };
        let (found, plain) = (paid(&month, rule()), paid(&month, None));
        for (code, costs) in [
            ("UNPAID_LEAVE", 20_000),
            ("SICK_LEAVE_REDUCED", 10_000),
            ("LATE", 20_000),
            (crate::calc::EARLY_LEAVE, 20_000),
            (crate::calc::SHORT_HOURS, 20_000),
            (crate::calc::WORK_DAYS_DEDUCTED, 20_000),
        ] {
            assert_eq!(amount(&found, code), costs, "{code}");
            assert_eq!(amount(&plain, code), costs * 11 / 10, "{code}");
        }
        assert_eq!(amount(&found, "OVERTIME"), amount(&plain, "OVERTIME"));
        for month in [&found, &plain] {
            assert_eq!(amount(month, crate::calc::WORK_DAYS_ADDED), 22_000);
        }
        // A full month pays the allowance, so an absent day takes its share.
        let full = EmployeeMonth {
            employed_days: 30,
            days_before_joining: 0,
            absent_days: 5,
            ..joined_on_the_21st()
        };
        assert_eq!(paid(&full, rule()), {
            let mut plain = paid(&full, None);
            for line in &mut plain.lines {
                line.formula = paid(&full, rule())
                    .lines
                    .into_iter()
                    .find(|other| other.code == line.code)
                    .and_then(|other| other.formula);
            }
            plain
        });
    }

    /// Whatever the formula pays in a part month, its days are never dearer than they are paid: all of them absent leave
    /// nothing below zero, and a formula that pays more for a part than its share costs no more than in a full month.
    #[test]
    fn all_days_of_a_part_month_absent_leave_nothing_below_zero() {
        let times = |by: &str| {
            let mut rule = as_without_a_formula();
            rule.extend([op(Operator::Times), number(by)]);
            rule
        };
        for rule in [
            only_in_a_full_month(),
            as_without_a_formula(),
            times("0.333333"),
            vec![number("77.77")],
            vec![var(Variable::FixedAmount)],
        ] {
            for employed in 1..30 {
                let month = EmployeeMonth {
                    employed_days: employed,
                    days_before_joining: 30 - employed,
                    absent_days: employed,
                    ..joined_on_the_21st()
                };
                let found = paid(&month, Some(rule.clone()));
                // One halala is the rounding of each line on its own, as without a formula.
                assert!(found.net >= -1, "{rule:?} {employed}: {}", found.net);
            }
        }
    }

    #[test]
    fn a_result_above_the_most_an_allowance_may_be_has_its_own_problem() {
        let rules = rules(&[("TRANSPORT", vec![number("1000000000.01")])]);
        let stops = rules
            .in_words(BTreeMap::new())
            .apply(&mut joined_on_the_21st());
        assert_eq!(stops[0].problem, LineProblem::AboveMaximum);
        assert!(stops[0].text_ar.contains("1,000,000,000"));
    }

    /// The name of an item that was deleted since is not its code.
    #[test]
    fn nobody_is_shown_the_code_of_a_deleted_item() {
        let gone = Part::Item {
            code: "PAY_0123456789ABCDEF".to_owned(),
        };
        let rules = rules(&[(
            "TRANSPORT",
            vec![var(Variable::FixedAmount), op(Operator::Plus), gone],
        )]);
        let mut month = joined_on_the_21st();
        assert!(rules.in_words(BTreeMap::new()).apply(&mut month).is_empty());
        let Some(ByFormula::Pays { rule: said, .. }) = month.by_formula.get("TRANSPORT") else {
            panic!("it is paid");
        };
        assert!(
            said.sentence.ar.contains("بند محذوف") && said.sentence.en.contains("Deleted item")
        );
        assert!(!serde_json::to_string(said).unwrap().contains("PAY_"));
    }

    #[test]
    fn a_stopped_formula_pays_nothing_and_stops_what_uses_it() {
        let item = |code: &str| Part::Item {
            code: code.to_owned(),
        };
        let found = rules(&[
            (
                "TRANSPORT",
                vec![
                    var(Variable::FixedAmount),
                    op(Operator::DividedBy),
                    item("FOOD"),
                ],
            ),
            ("PHONE", vec![item("TRANSPORT")]),
        ]);
        let mut month = month(30, 30, 0, DayRules::default());
        let stops = found.in_words(BTreeMap::new()).apply(&mut month);
        let said: Vec<_> = stops.iter().map(|s| (s.code.as_str(), s.problem)).collect();
        assert_eq!(
            said,
            [
                ("TRANSPORT", LineProblem::DividedByZero),
                ("PHONE", LineProblem::UsesStoppedItem)
            ]
        );
        let paid = calculate(&month);
        let earns = |line: &&PayLine| line.kind == LineKind::Earning;
        assert!(
            paid.lines
                .iter()
                .filter(earns)
                .all(|line| line.code != "TRANSPORT" && line.code != "PHONE")
        );
    }

    #[test]
    fn what_a_run_keeps_reads_back_the_same() {
        assert_eq!(RunRules::default().as_json().unwrap(), None);
        let kept = rules(&[("TRANSPORT", as_without_a_formula())])
            .as_json()
            .unwrap()
            .unwrap();
        let back: Stored = serde_json::from_value(kept).unwrap();
        assert_eq!(back["TRANSPORT"], as_without_a_formula());
    }
}
