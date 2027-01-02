//! From the list of parts to a checked tree. Three steps, each only when the one before found nothing: the parts and their
//! neighbours, the tree, the kinds of the values.

use std::collections::{BTreeMap, BTreeSet};

use super::exact::Exact;
use super::parts::{Function, Operator, Part, TextValue, Variable};
use super::problem::{Problem, ProblemCode};
use super::work::{Value, Values};

/// How large a formula may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub parts: usize,
    /// Brackets inside each other, those of functions included.
    pub depth: usize,
}

impl Limits {
    /// What a person types into the frame of an item that is worked out from attendance or leave.
    pub const BASE: Limits = Limits {
        parts: 60,
        depth: 10,
    };
    /// A whole stored formula, with its frame.
    pub const WHOLE: Limits = Limits {
        parts: 400,
        depth: 12,
    };
}

/// What a formula of one item may name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vocabulary {
    pub variables: Vec<Variable>,
    /// Code of an item → it is in use. The item whose formula this is may always be named.
    pub items: BTreeMap<String, bool>,
    /// The code of the item whose formula this is; empty when it is the formula of no item.
    pub own: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Node {
    /// The part it stands for, for a problem about it.
    pub at: usize,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum What {
    Number(Exact),
    Text(TextValue),
    Condition(bool),
    Variable(Variable),
    Item(String),
    Negated(Box<Node>),
    Two(Operator, Box<Node>, Box<Node>),
    Call(Function, Vec<Node>),
}

/// A formula that was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formula {
    parts: Vec<Part>,
    pub(super) root: Node,
}

impl Formula {
    /// The checked formula, or every problem of the first step that found one, in the order of the parts. `vocabulary` None:
    /// a stored formula that was checked when it was saved; every variable and item is taken as it stands.
    pub fn read(
        parts: &[Part],
        limits: Limits,
        vocabulary: Option<&Vocabulary>,
    ) -> Result<Self, Vec<Problem>> {
        if parts.is_empty() {
            return Err(vec![Problem::whole(ProblemCode::Empty)]);
        }
        if parts.len() > limits.parts {
            return Err(vec![Problem::whole(ProblemCode::TooManyParts)]);
        }
        let mut problems = words(parts, vocabulary);
        problems.extend(neighbours(parts));
        problems.extend(brackets(parts, limits.depth));
        if !problems.is_empty() {
            problems.sort_by_key(|problem| problem.at);
            return Err(problems);
        }
        let mut reader = Reader { parts, next: 0 };
        let root = reader.comparison().map_err(|problem| vec![problem])?;
        if reader.next < parts.len() {
            // Unreachable after the steps above; never accept a formula that was not read to its end.
            return Err(vec![reader.missing()]);
        }
        let kind = kind_of(&root, &mut problems);
        if problems.is_empty() && kind != Some(Kind::Number) {
            problems.push(Problem::whole(ProblemCode::ResultNotNumber));
        }
        if problems.is_empty() {
            Ok(Formula {
                parts: parts.to_vec(),
                root,
            })
        } else {
            problems.sort_by_key(|problem| problem.at);
            Err(problems)
        }
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The codes of the items it names, its own one included when it names it.
    pub fn items(&self) -> BTreeSet<&str> {
        self.parts
            .iter()
            .filter_map(|part| match part {
                Part::Item { code } => Some(code.as_str()),
                _ => None,
            })
            .collect()
    }

    pub fn variables(&self) -> BTreeSet<Variable> {
        self.parts
            .iter()
            .filter_map(|part| match part {
                Part::Variable { key } => Variable::from_key(key),
                _ => None,
            })
            .collect()
    }
}

/// `frame` with `base` between brackets in every place that is None: how the formula of an item that is worked out from
/// attendance or leave is put together. Read the base alone with [`Limits::BASE`] first.
pub fn in_frame(frame: &[Option<Part>], base: &[Part]) -> Vec<Part> {
    let mut whole = Vec::with_capacity(frame.len() + base.len() + 1);
    for part in frame {
        match part {
            Some(part) => whole.push(part.clone()),
            None => {
                whole.push(Part::Open);
                whole.extend_from_slice(base);
                whole.push(Part::Close);
            }
        }
    }
    whole
}

/// Numbers, texts, variables and items that are not there.
fn words(parts: &[Part], vocabulary: Option<&Vocabulary>) -> Vec<Problem> {
    let problem = |part: &Part| match part {
        Part::Number { value } => Exact::parse(value)
            .is_none()
            .then_some(ProblemCode::InvalidNumber),
        Part::Text { value } => TextValue::from_key(value)
            .is_none()
            .then_some(ProblemCode::UnknownText),
        Part::Variable { key } => match Variable::from_key(key) {
            None => Some(ProblemCode::UnknownVariable),
            Some(variable) => vocabulary
                .is_some_and(|known| !known.variables.contains(&variable))
                .then_some(ProblemCode::VariableNotAllowed),
        },
        Part::Item { code } => vocabulary
            // No own item is an empty `own`: an item without a code is never that one.
            .filter(|known| known.own != *code || code.is_empty())
            .and_then(|known| match known.items.get(code) {
                None => Some(ProblemCode::UnknownItem),
                Some(false) => Some(ProblemCode::ItemOff),
                Some(true) => None,
            }),
        _ => None,
    };
    parts
        .iter()
        .enumerate()
        .filter_map(|(at, part)| problem(part).map(|code| Problem::at(code, at)))
        .collect()
}

/// Two parts beside each other that cannot be, and a wrong start or end.
fn neighbours(parts: &[Part]) -> Vec<Problem> {
    use Part::{Close, Comma, Function, Open, Operator as Op};
    use ProblemCode as P;
    let minus = Op {
        name: Operator::Minus,
    };
    let mut problems = Vec::new();
    if let Some(first @ Op { .. }) = parts.first()
        && *first != minus
    {
        problems.push(Problem::at(P::StartsWithOperator, 0));
    }
    for (at, pair) in parts.windows(2).enumerate() {
        let [before, after] = pair else { continue };
        let code = match (before, after) {
            (Function { .. }, Open) => None,
            (Function { .. }, _) => Some(P::FunctionWithoutBrackets),
            (Op { name: symbol }, Op { .. }) => {
                (!symbol.compares() || *after != minus).then_some(P::OperatorsTogether)
            }
            (Op { .. }, Close) => Some(P::OperatorBeforeClose),
            (Op { .. } | Open | Comma, Comma) | (Comma, Close) => Some(P::ValueMissing),
            (Open, Op { .. }) => (*after != minus).then_some(P::OperatorAfterOpen),
            (Open, Close) => Some(P::EmptyBrackets),
            (Comma, Op { .. }) => (*after != minus).then_some(P::ValueMissing),
            (Op { .. } | Open | Comma, _) | (_, Op { .. } | Close | Comma) => None,
            (Close, _) => Some(P::OperatorMissingAfterClose),
            (_, Open) => Some(P::OperatorMissingBeforeOpen),
            (Part::Number { .. }, Part::Number { .. }) => Some(P::OperatorMissingBetweenNumbers),
            _ => Some(P::OperatorMissingBetweenValues),
        };
        // The place of the second part: that is where something is missing.
        problems.extend(code.map(|code| Problem::at(code, at + 1)));
    }
    let end = parts.len() - 1;
    match parts.last() {
        Some(Op { .. }) => problems.push(Problem::at(P::EndsWithOperator, end)),
        Some(Function { .. }) => problems.push(Problem::at(P::FunctionWithoutBrackets, end)),
        _ => {}
    }
    problems
}

/// Brackets that do not match, stand too deep, and commas that are not between the values of a function.
fn brackets(parts: &[Part], depth: usize) -> Vec<Problem> {
    let mut problems = Vec::new();
    // (place, it is the bracket of a function)
    let mut open: Vec<(usize, bool)> = Vec::new();
    let mut too_deep = false;
    for (at, part) in parts.iter().enumerate() {
        match part {
            Part::Open => {
                let of_function = at > 0 && matches!(parts[at - 1], Part::Function { .. });
                open.push((at, of_function));
                if open.len() > depth && !too_deep {
                    too_deep = true;
                    problems.push(Problem::at(ProblemCode::TooDeep, at));
                }
            }
            Part::Close => {
                if open.pop().is_none() {
                    problems.push(Problem::at(ProblemCode::CloseWithoutOpen, at));
                }
            }
            Part::Comma if !open.last().is_some_and(|(_, of_function)| *of_function) => {
                problems.push(Problem::at(ProblemCode::CommaOutsideFunction, at));
            }
            _ => {}
        }
    }
    problems.extend(
        open.into_iter()
            .map(|(at, _)| Problem::at(ProblemCode::OpenWithoutClose, at)),
    );
    problems
}

/// Comparison, then + and −, then × and ÷, then a value. It goes deeper only at a bracket, so [`Limits::depth`] bounds it.
struct Reader<'a> {
    parts: &'a [Part],
    next: usize,
}

impl Reader<'_> {
    fn missing(&self) -> Problem {
        Problem::at(
            ProblemCode::ValueMissing,
            self.next.min(self.parts.len().saturating_sub(1)),
        )
    }

    /// The next part when it is an operator that `fits`; then it is read.
    fn operator(&mut self, fits: impl Fn(Operator) -> bool) -> Option<(usize, Operator)> {
        match self.parts.get(self.next) {
            Some(Part::Operator { name: symbol }) if fits(*symbol) => {
                self.next += 1;
                Some((self.next - 1, *symbol))
            }
            _ => None,
        }
    }

    fn chain(
        &mut self,
        fits: impl Fn(Operator) -> bool,
        side: impl Fn(&mut Self) -> Result<Node, Problem>,
    ) -> Result<Node, Problem> {
        let mut left = side(self)?;
        while let Some((at, symbol)) = self.operator(&fits) {
            let right = side(self)?;
            left = Node {
                at,
                what: What::Two(symbol, Box::new(left), Box::new(right)),
            };
        }
        Ok(left)
    }

    fn comparison(&mut self) -> Result<Node, Problem> {
        self.chain(Operator::compares, Self::sum)
    }

    fn sum(&mut self) -> Result<Node, Problem> {
        let minus = self.operator(|symbol| symbol == Operator::Minus);
        let mut first = self.product()?;
        if let Some((at, _)) = minus {
            first = Node {
                at,
                what: What::Negated(Box::new(first)),
            };
        }
        let mut left = first;
        while let Some((at, symbol)) =
            self.operator(|symbol| matches!(symbol, Operator::Plus | Operator::Minus))
        {
            let right = self.product()?;
            left = Node {
                at,
                what: What::Two(symbol, Box::new(left), Box::new(right)),
            };
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<Node, Problem> {
        self.chain(
            |symbol| matches!(symbol, Operator::Times | Operator::DividedBy),
            Self::value,
        )
    }

    fn value(&mut self) -> Result<Node, Problem> {
        let at = self.next;
        let missing = self.missing();
        let part = self.parts.get(at).ok_or_else(|| missing.clone())?;
        self.next += 1;
        let what = match part {
            Part::Number { value } => What::Number(Exact::parse(value).ok_or(missing)?),
            Part::Text { value } => What::Text(TextValue::from_key(value).ok_or(missing)?),
            Part::Boolean { value } => What::Condition(*value),
            Part::Variable { key } => What::Variable(Variable::from_key(key).ok_or(missing)?),
            Part::Item { code } => What::Item(code.clone()),
            Part::Open => {
                let inside = self.comparison()?;
                self.close()?;
                return Ok(inside);
            }
            Part::Function { name } => {
                // Its open bracket: `neighbours` saw it.
                self.next += 1;
                let mut values = vec![self.comparison()?];
                while self.parts.get(self.next) == Some(&Part::Comma) {
                    self.next += 1;
                    values.push(self.comparison()?);
                }
                self.close()?;
                What::Call(*name, values)
            }
            Part::Operator { .. } | Part::Close | Part::Comma => return Err(missing),
        };
        Ok(Node { at, what })
    }

    fn close(&mut self) -> Result<(), Problem> {
        if self.parts.get(self.next) == Some(&Part::Close) {
            self.next += 1;
            Ok(())
        } else {
            Err(self.missing())
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Number,
    Condition,
    Text,
}

/// The kind of a value; None when a problem inside it was found already.
fn kind_of(node: &Node, problems: &mut Vec<Problem>) -> Option<Kind> {
    match &node.what {
        What::Number(_) | What::Item(_) => Some(Kind::Number),
        What::Text(_) => Some(Kind::Text),
        What::Condition(_) => Some(Kind::Condition),
        What::Variable(variable) if variable.is_text() => Some(Kind::Text),
        What::Variable(variable) if variable.is_condition() => Some(Kind::Condition),
        What::Variable(_) => Some(Kind::Number),
        What::Negated(value) => {
            expect(value, Kind::Number, problems);
            Some(Kind::Number)
        }
        What::Two(symbol, left, right) if symbol.compares() => {
            let kinds = (kind_of(left, problems), kind_of(right, problems));
            match kinds {
                (Some(Kind::Text), Some(Kind::Text)) if *symbol == Operator::Equal => {}
                (Some(Kind::Text), Some(_)) | (Some(_), Some(Kind::Text)) => {
                    problems.push(Problem::at(ProblemCode::TextOnlyEquals, node.at));
                }
                _ => {
                    for (side, kind) in [(left, kinds.0), (right, kinds.1)] {
                        if kind == Some(Kind::Condition) {
                            problems.push(Problem::at(ProblemCode::NumberExpected, side.at));
                        }
                    }
                }
            }
            Some(Kind::Condition)
        }
        What::Two(symbol, left, right) => {
            expect(left, Kind::Number, problems);
            expect(right, Kind::Number, problems);
            if *symbol == Operator::DividedBy && is_always_zero(right) {
                problems.push(Problem::at(ProblemCode::DivisionByZero, node.at));
            }
            Some(Kind::Number)
        }
        What::Call(function, values) => call_kind(node.at, *function, values, problems),
    }
}

fn expect(node: &Node, kind: Kind, problems: &mut Vec<Problem>) {
    if let Some(found) = kind_of(node, problems)
        && found != kind
    {
        let code = match kind {
            Kind::Condition => ProblemCode::ConditionExpected,
            Kind::Number | Kind::Text => ProblemCode::NumberExpected,
        };
        problems.push(Problem::at(code, node.at));
    }
}

fn call_kind(
    at: usize,
    function: Function,
    values: &[Node],
    problems: &mut Vec<Problem>,
) -> Option<Kind> {
    let (fewest, most) = function.takes();
    if values.len() < fewest || most.is_some_and(|most| values.len() > most) {
        problems.push(Problem::at(ProblemCode::WrongNumberOfValues, at));
        return None;
    }
    match (function, values) {
        (Function::If, [condition, then, otherwise]) => {
            expect(condition, Kind::Condition, problems);
            let (then, otherwise) = (kind_of(then, problems)?, kind_of(otherwise, problems)?);
            if then != otherwise {
                problems.push(Problem::at(ProblemCode::BranchesDiffer, at));
                return None;
            }
            Some(then)
        }
        (Function::And | Function::Or | Function::Not, _) => {
            for value in values {
                expect(value, Kind::Condition, problems);
            }
            Some(Kind::Condition)
        }
        (Function::Round | Function::RoundDown | Function::RoundUp, [number, decimals @ ..]) => {
            expect(number, Kind::Number, problems);
            for decimals in decimals {
                if decimals_of(decimals).is_none() {
                    problems.push(Problem::at(ProblemCode::InvalidDecimals, decimals.at));
                }
            }
            Some(Kind::Number)
        }
        _ => {
            for value in values {
                expect(value, Kind::Number, problems);
            }
            if let (Function::Mod, [_, divisor]) = (function, values)
                && is_always_zero(divisor)
            {
                problems.push(Problem::at(ProblemCode::DivisionByZero, at));
            }
            Some(Kind::Number)
        }
    }
}

/// The decimals of a rounding, when they are written as a whole number from 0 to 12.
pub(super) fn decimals_of(node: &Node) -> Option<u32> {
    let What::Number(number) = &node.what else {
        return None;
    };
    (0..=12u32).find(|decimals| *number == Exact::whole(i64::from(*decimals)))
}

/// It names nobody's value and is zero.
fn is_always_zero(node: &Node) -> bool {
    fn is_constant(node: &Node) -> bool {
        match &node.what {
            What::Variable(_) | What::Item(_) => false,
            What::Number(_) | What::Text(_) | What::Condition(_) => true,
            What::Negated(value) => is_constant(value),
            What::Two(_, left, right) => is_constant(left) && is_constant(right),
            What::Call(_, values) => values.iter().all(is_constant),
        }
    }
    is_constant(node)
        && matches!(
            super::work::value_of(node, &Values::default()),
            Ok(Value::Number(number)) if number.is_zero()
        )
}
