//! A checked formula with the values of one person.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use super::exact::{Exact, Rounding};
use super::parts::{Function, Operator, TextValue, Variable};
use super::problem::LineProblem;
use super::read::{Formula, Node, What, decimals_of};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Number(Exact),
    Text(TextValue),
    Condition(bool),
}

/// What the variables and the items are for one person. Money is in riyals ([`Exact::from_halalas`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Values {
    pub variables: BTreeMap<Variable, Value>,
    pub items: BTreeMap<String, Exact>,
}

impl Formula {
    /// The exact result. It may be below zero: [`work_out_line`] refuses that.
    pub fn work_out(&self, values: &Values) -> Result<Exact, LineProblem> {
        number(value_of(&self.root, values)?)
    }
}

/// The amount of a line: the exact result, and the same in halalas, rounded once.
pub fn work_out_line(formula: &Formula, values: &Values) -> Result<(Exact, i64), LineProblem> {
    let exact = formula.work_out(values)?;
    if exact.is_negative() {
        return Err(LineProblem::BelowZero);
    }
    let halalas = exact.to_halalas().ok_or(LineProblem::TooLarge)?;
    Ok((exact, halalas))
}

/// The kinds were checked when the formula was read: another kind here is a missing value, never a guess.
fn number(value: Value) -> Result<Exact, LineProblem> {
    match value {
        Value::Number(number) => Ok(number),
        _ => Err(LineProblem::ValueMissing),
    }
}

fn condition(value: Value) -> Result<bool, LineProblem> {
    match value {
        Value::Condition(condition) => Ok(condition),
        _ => Err(LineProblem::ValueMissing),
    }
}

pub(super) fn value_of(node: &Node, values: &Values) -> Result<Value, LineProblem> {
    let of = |node: &Node| value_of(node, values);
    Ok(match &node.what {
        What::Number(value) => Value::Number(*value),
        What::Text(value) => Value::Text(*value),
        What::Condition(value) => Value::Condition(*value),
        What::Variable(variable) => *values
            .variables
            .get(variable)
            .ok_or(LineProblem::ValueMissing)?,
        What::Item(code) => {
            Value::Number(*values.items.get(code).ok_or(LineProblem::ValueMissing)?)
        }
        What::Negated(value) => Value::Number(number(of(value)?)?.negated()),
        What::Two(symbol, left, right) => two(*symbol, of(left)?, of(right)?)?,
        What::Call(Function::If, branches) => {
            let [test, then, otherwise] = branches.as_slice() else {
                return Err(LineProblem::ValueMissing);
            };
            // Only the branch it takes.
            if condition(of(test)?)? {
                of(then)?
            } else {
                of(otherwise)?
            }
        }
        // From the left, and no further than the answer is known: AND(x > 0, 1 / x > 2) divides by no zero.
        What::Call(function @ (Function::And | Function::Or), conditions) => {
            let decides = *function == Function::Or;
            for node in conditions {
                if condition(of(node)?)? == decides {
                    return Ok(Value::Condition(decides));
                }
            }
            Value::Condition(!decides)
        }
        What::Call(Function::Not, conditions) => {
            let only = conditions.first().ok_or(LineProblem::ValueMissing)?;
            Value::Condition(!condition(of(only)?)?)
        }
        What::Call(
            function @ (Function::Round | Function::RoundDown | Function::RoundUp),
            values,
        ) => {
            let (first, rest) = values.split_first().ok_or(LineProblem::ValueMissing)?;
            let decimals = rest
                .first()
                .map_or(Some(0), decimals_of)
                .ok_or(LineProblem::ValueMissing)?;
            let how = match function {
                Function::RoundDown => Rounding::TowardZero,
                Function::RoundUp => Rounding::AwayFromZero,
                _ => Rounding::Nearest,
            };
            Value::Number(fits(number(of(first)?)?.rounded(decimals, how))?)
        }
        What::Call(function, numbers) => {
            let numbers: Vec<Exact> = numbers
                .iter()
                .map(|node| number(of(node)?))
                .collect::<Result<_, _>>()?;
            Value::Number(of_numbers(*function, &numbers)?)
        }
    })
}

fn fits<T>(number: Option<T>) -> Result<T, LineProblem> {
    number.ok_or(LineProblem::TooLarge)
}

fn two(symbol: Operator, left: Value, right: Value) -> Result<Value, LineProblem> {
    if let (Operator::Equal, Value::Text(left), Value::Text(right)) = (symbol, left, right) {
        return Ok(Value::Condition(left == right));
    }
    let (left, right) = (number(left)?, number(right)?);
    Ok(match symbol {
        Operator::Plus => Value::Number(fits(left.plus(right))?),
        Operator::Minus => Value::Number(fits(left.minus(right))?),
        Operator::Times => Value::Number(fits(left.times(right))?),
        Operator::DividedBy => Value::Number(divide(left, right)?),
        _ => {
            let order = fits(left.compared(right))?;
            Value::Condition(match symbol {
                Operator::Less => order == Ordering::Less,
                Operator::LessOrEqual => order != Ordering::Greater,
                Operator::More => order == Ordering::Greater,
                Operator::MoreOrEqual => order != Ordering::Less,
                _ => order == Ordering::Equal,
            })
        }
    })
}

fn divide(number: Exact, by: Exact) -> Result<Exact, LineProblem> {
    if by.is_zero() {
        return Err(LineProblem::DividedByZero);
    }
    fits(number.divided_by(by))
}

fn of_numbers(function: Function, numbers: &[Exact]) -> Result<Exact, LineProblem> {
    let (first, rest) = numbers.split_first().ok_or(LineProblem::ValueMissing)?;
    let first = *first;
    match function {
        Function::Min | Function::Max => {
            let wanted = if function == Function::Min {
                Ordering::Less
            } else {
                Ordering::Greater
            };
            rest.iter().try_fold(first, |best, number| {
                let order = fits(number.compared(best))?;
                Ok(if order == wanted { *number } else { best })
            })
        }
        Function::Floor => fits(first.rounded(0, Rounding::Down)),
        Function::Ceil => fits(first.rounded(0, Rounding::Up)),
        Function::Abs if first.is_negative() => Ok(first.negated()),
        Function::Abs => Ok(first),
        Function::Sqrt if first.is_negative() => Err(LineProblem::RootBelowZero),
        Function::Sqrt => fits(first.root()),
        Function::Mod => {
            let by = *rest.first().ok_or(LineProblem::ValueMissing)?;
            if by.is_zero() {
                return Err(LineProblem::DividedByZero);
            }
            fits(first.modulo(by))
        }
        // The functions of conditions and the roundings are worked out by the caller.
        _ => Err(LineProblem::ValueMissing),
    }
}
