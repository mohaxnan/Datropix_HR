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
//! **The full wage.** The same formula for a full month. Absence, overtime, unpaid leave and the limits of the law go on
//! measuring the full wage, so they follow the wage the formula really gives.
//!
//! **Stopped.** When the formula cannot be worked out for a person, or gives less than zero, he gets no line of it but a named
//! problem ([`FormulaStop`]), and the run cannot be sent ([`crate::sending`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use uuid::Uuid;

use crate::calc::{ByFormula, EmployeeMonth};
use crate::components::{MAX_AMOUNT, READY_ALLOWANCES};
use crate::entry_names::label;
use crate::formula::{
    Exact, Formula, ItemName, Limits, LineProblem, Part, Sentence, TextValue, Value, Values,
    Variable, order_of, sentence, work_out_line,
};
use crate::payslips::PayComponentName;
use crate::query_failed;

/// Warning of a payslip with a [`FormulaStop`], and the code of what stops the run.
pub(crate) const FORMULA_STOPPED: &str = "FORMULA_STOPPED";

/// How a line came about: the rule and the values used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LineFormula {
    pub sentence: Sentence,
    /// Each value once, in the order of the formula.
    pub values: Vec<LineFormulaValue>,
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

    /// Works out the allowances of `month` that have a formula, and answers what could not be.
    pub(crate) fn apply(
        &self,
        month: &mut EmployeeMonth,
        names: &BTreeMap<String, ItemName>,
    ) -> Vec<FormulaStop> {
        let mut stops = Vec::new();
        if self.formulas.is_empty() {
            return stops;
        }
        // The amounts entered for him, before any formula. Two rows of one code are one allowance.
        let mut entered: BTreeMap<String, i64> = BTreeMap::new();
        for (code, amount) in &month.recurring {
            *entered.entry(code.clone()).or_default() += amount;
        }
        let (paid_days, of_days) = month.paid_share();
        let mut this_month = Worked::new(month, &entered, paid_days, of_days);
        let mut full_month = Worked::new(month, &entered, of_days, of_days);
        for (code, formula) in &self.formulas {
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
                (Ok(now), Ok((full, _))) => {
                    let (paid, values) = if paid_days > 0 { now } else { (0, Vec::new()) };
                    let rule = LineFormula {
                        sentence: sentence(formula.parts(), code, names),
                        values: shown(values, names),
                    };
                    (ByFormula::Pays(paid, rule), full)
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
        stops
    }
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
    stopped: BTreeSet<String>,
}

/// A name of the formula and its value.
type Used = (Part, String);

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
            // A run pays the days of an ordinary month; leave that is paid ahead is settled elsewhere.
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
        items.insert("HOUSING".to_owned(), Exact::from_halalas(month.housing));
        items.insert("OTHER".to_owned(), Exact::from_halalas(month.other));
        Worked {
            values: Values { variables, items },
            stopped: BTreeSet::new(),
        }
    }

    /// The halalas of `code` and the values used. Afterwards its name means the result.
    fn work_out(
        &mut self,
        code: &str,
        formula: &Formula,
        entered: i64,
    ) -> Result<(i64, Vec<Used>), LineProblem> {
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
                    Err(LineProblem::TooLarge)
                } else {
                    Ok((exact, halalas))
                }
            })
        };
        match worked {
            Ok((exact, halalas)) => {
                let used = self.used(formula);
                self.values.items.insert(code.to_owned(), exact);
                Ok((halalas, used))
            }
            Err(problem) => {
                self.stopped.insert(code.to_owned());
                Err(problem)
            }
        }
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
    let contract = ["HOUSING", "OTHER"]
        .into_iter()
        .filter_map(|code| label(code).map(|names| (code.to_owned(), both(names))));
    let ready = READY_ALLOWANCES
        .iter()
        .map(|(code, ar, en)| ((*code).to_owned(), both((ar, en))));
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
        AttendanceMinutes, DayRules, LEGAL_OVERTIME_PREMIUM_BP, LateRule, LineKind, PayLine,
        Proration, calculate,
    };
    use crate::formula::Operator;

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
                assert!(both.apply(&mut by_rule, &BTreeMap::new()).is_empty());
                let (plain, by_rule) = (calculate(&plain), calculate(&by_rule));
                assert!(by_rule.lines.iter().any(|line| line.formula.is_some()));
                assert_eq!(without_rule(by_rule.lines), plain.lines);
                assert_eq!(by_rule.net, plain.net, "{proration:?} {days} {before}");
            }
        }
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
        let stops = found.apply(&mut month, &BTreeMap::new());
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
