//! The chain condition language (spec §6 "small, safe expression set — no code eval"; design delta
//! D4). A condition is JSON parsed into a CLOSED enum; evaluating it is a match over that enum.
//! There is no interpreter, no string expression and no way to call code.
//!
//! ```json
//! {"all": [{"field": "request.days", "op": "gt", "value": 5},
//!          {"any": [{"field": "employee.grade", "op": "in", "value": ["g7", "g8"]}]}]}
//! ```
//!
//! Facts are flat JSON objects of text (≤ 200 chars), integers (money in halalas) and booleans
//! ([`validate_facts`]); `request.*` fields read the request's facts, `employee.*` fields read the
//! subject's facts from the org directory, `result.*` fields read what a task gave back (task rules
//! only, T-0199: [`Condition::parse_with_result`]; a chain condition may not name them). A missing
//! fact or a type mismatch makes a leaf false (only `is_not_set` is true on a missing fact): no
//! error, no guess.
//!
//! A list fact (only `employee.*`: the groups he is in, the units and managers above him) is a JSON
//! array of text; it takes `has_any` / `has_none` with a list, and `is_set` (not empty) /
//! `is_not_set`. `has_none` is true on an empty list and false on a missing fact.

use kernel::{AppError, FieldError};
use serde_json::{Map, Value};

use crate::field_error;

/// A flat object of fact values (text / integer / boolean).
pub type Facts = Map<String, Value>;

pub const MAX_DEPTH: usize = 4;
pub const MAX_LEAVES: usize = 50;
pub const MAX_LIST: usize = 100;
pub const MAX_TEXT: usize = 200;
pub const MAX_FACTS: usize = 50;

/// A parsed, validated condition.
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Leaf(Leaf),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    pub source: Source,
    pub key: String,
    pub op: Op,
    pub value: Operand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Request,
    Employee,
    /// The answers of the task before (task rules only).
    Result,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    In,
    NotIn,
    IsSet,
    IsNotSet,
    /// A list fact (`employee.group_ids`) holds at least one of the values.
    HasAny,
    /// A list fact holds none of the values (also when it is empty).
    HasNone,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    None,
    One(Scalar),
    List(Vec<Scalar>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Scalar {
    Text(String),
    Int(i64),
    Bool(bool),
}

impl Scalar {
    fn from_json(value: &Value) -> Option<Scalar> {
        match value {
            Value::String(text) if text.chars().count() <= MAX_TEXT => {
                Some(Scalar::Text(text.clone()))
            }
            Value::Number(number) => number.as_i64().map(Scalar::Int),
            Value::Bool(flag) => Some(Scalar::Bool(*flag)),
            _ => None,
        }
    }
}

impl Condition {
    /// Parses and validates a stored or submitted condition. Errors name the JSON path
    /// (`condition.all[1].op`) and never echo a value.
    pub fn parse(value: &Value) -> Result<Condition, AppError> {
        Self::parse_sources(value, false)
    }

    /// [`Condition::parse`] that also accepts `result.*` fields (a task line after another one).
    pub fn parse_with_result(value: &Value) -> Result<Condition, AppError> {
        Self::parse_sources(value, true)
    }

    fn parse_sources(value: &Value, allow_result: bool) -> Result<Condition, AppError> {
        let mut leaves = 0;
        let mut problems = Vec::new();
        let parsed = parse_node(value, "condition", 1, &mut leaves, &mut problems);
        if leaves > MAX_LEAVES {
            problems.push(field_error("condition", "TOO_MANY_LEAVES"));
        }
        if !allow_result && parsed.as_ref().is_some_and(Condition::names_result) {
            problems.push(field_error("condition", "RESULT_NOT_ALLOWED"));
        }
        match parsed {
            Some(condition) if problems.is_empty() => Ok(condition),
            _ => Err(AppError::validation(problems)),
        }
    }

    /// Does any leaf read a `result.*` field?
    fn names_result(&self) -> bool {
        match self {
            Condition::All(items) | Condition::Any(items) => {
                items.iter().any(Condition::names_result)
            }
            Condition::Leaf(leaf) => leaf.source == Source::Result,
        }
    }

    /// True when the condition holds for these facts (a `result.*` leaf sees no result).
    pub fn matches(&self, request: &Facts, employee: &Facts) -> bool {
        self.matches_with_result(request, employee, &Facts::new())
    }

    /// True when the condition holds for these facts and this task result.
    pub fn matches_with_result(&self, request: &Facts, employee: &Facts, result: &Facts) -> bool {
        let holds = |item: &Condition| item.matches_with_result(request, employee, result);
        match self {
            Condition::All(items) => items.iter().all(holds),
            Condition::Any(items) => items.iter().any(holds),
            Condition::Leaf(leaf) => leaf.matches(match leaf.source {
                Source::Request => request,
                Source::Employee => employee,
                Source::Result => result,
            }),
        }
    }
}

impl Leaf {
    fn matches(&self, facts: &Facts) -> bool {
        let raw = facts.get(&self.key).filter(|value| !value.is_null());
        // A list fact (the employee's groups, the units above him): its own two operators and
        // presence; every other operator is a type mismatch, so false.
        if let Some(Value::Array(items)) = raw {
            let held: Vec<Scalar> = items.iter().filter_map(Scalar::from_json).collect();
            return match (self.op, &self.value) {
                (Op::IsSet, _) => !held.is_empty(),
                (Op::IsNotSet, _) => held.is_empty(),
                (Op::HasAny, Operand::List(list)) => held.iter().any(|one| list.contains(one)),
                (Op::HasNone, Operand::List(list)) => !held.iter().any(|one| list.contains(one)),
                _ => false,
            };
        }
        let fact = raw.and_then(Scalar::from_json);
        match (self.op, fact, &self.value) {
            (Op::IsSet, fact, _) => fact.is_some(),
            (Op::IsNotSet, fact, _) => fact.is_none(),
            (_, None, _) => false,
            (Op::In, Some(fact), Operand::List(list)) => list.contains(&fact),
            (Op::NotIn, Some(fact), Operand::List(list)) => !list.contains(&fact),
            (op, Some(fact), Operand::One(value)) => compare(op, &fact, value),
            _ => false,
        }
    }
}

fn compare(op: Op, fact: &Scalar, value: &Scalar) -> bool {
    use std::cmp::Ordering;
    let ordering = match (fact, value) {
        (Scalar::Int(a), Scalar::Int(b)) => a.cmp(b),
        (Scalar::Text(a), Scalar::Text(b)) => a.as_bytes().cmp(b.as_bytes()),
        (Scalar::Bool(a), Scalar::Bool(b)) => {
            return match op {
                Op::Eq => a == b,
                Op::Ne => a != b,
                _ => false,
            };
        }
        _ => return false,
    };
    match op {
        Op::Eq => ordering == Ordering::Equal,
        Op::Ne => ordering != Ordering::Equal,
        Op::Lt => ordering == Ordering::Less,
        Op::Lte => ordering != Ordering::Greater,
        Op::Gt => ordering == Ordering::Greater,
        Op::Gte => ordering != Ordering::Less,
        _ => false,
    }
}

fn parse_node(
    value: &Value,
    path: &str,
    depth: usize,
    leaves: &mut usize,
    problems: &mut Vec<FieldError>,
) -> Option<Condition> {
    let Some(object) = value.as_object() else {
        problems.push(field_error(path, "INVALID_VALUE"));
        return None;
    };
    if depth > MAX_DEPTH {
        problems.push(field_error(path, "TOO_DEEP"));
        return None;
    }
    for (key, build) in [
        ("all", Condition::All as fn(Vec<Condition>) -> Condition),
        ("any", Condition::Any),
    ] {
        if let Some(items) = object.get(key) {
            let path = format!("{path}.{key}");
            if object.len() != 1 {
                problems.push(field_error(path, "UNKNOWN_KEYS"));
                return None;
            }
            let Some(items) = items.as_array().filter(|items| !items.is_empty()) else {
                problems.push(field_error(path, "INVALID_VALUE"));
                return None;
            };
            let parsed: Vec<Option<Condition>> = items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    parse_node(item, &format!("{path}[{i}]"), depth + 1, leaves, problems)
                })
                .collect();
            return parsed.into_iter().collect::<Option<Vec<_>>>().map(build);
        }
    }
    *leaves += 1;
    parse_leaf(object, path, problems).map(Condition::Leaf)
}

fn parse_leaf(
    object: &Map<String, Value>,
    path: &str,
    problems: &mut Vec<FieldError>,
) -> Option<Leaf> {
    if object
        .keys()
        .any(|key| !matches!(key.as_str(), "field" | "op" | "value"))
    {
        problems.push(field_error(path, "UNKNOWN_KEYS"));
        return None;
    }
    let field = object.get("field").and_then(Value::as_str);
    let (source, key) = match field.and_then(|field| field.split_once('.')) {
        Some(("request", key)) if is_fact_key(key) => (Source::Request, key.to_owned()),
        Some(("employee", key)) if is_fact_key(key) => (Source::Employee, key.to_owned()),
        Some(("result", key)) if is_fact_key(key) => (Source::Result, key.to_owned()),
        _ => {
            problems.push(field_error(format!("{path}.field"), "INVALID_VALUE"));
            return None;
        }
    };
    let op = match object.get("op").and_then(Value::as_str) {
        Some("eq") => Op::Eq,
        Some("ne") => Op::Ne,
        Some("lt") => Op::Lt,
        Some("lte") => Op::Lte,
        Some("gt") => Op::Gt,
        Some("gte") => Op::Gte,
        Some("in") => Op::In,
        Some("not_in") => Op::NotIn,
        Some("is_set") => Op::IsSet,
        Some("is_not_set") => Op::IsNotSet,
        Some("has_any") => Op::HasAny,
        Some("has_none") => Op::HasNone,
        _ => {
            problems.push(field_error(format!("{path}.op"), "INVALID_VALUE"));
            return None;
        }
    };
    let raw = object.get("value");
    let value_path = format!("{path}.value");
    let value = match op {
        Op::IsSet | Op::IsNotSet => {
            if raw.is_some() {
                problems.push(field_error(value_path, "NOT_ALLOWED"));
                return None;
            }
            Operand::None
        }
        Op::In | Op::NotIn | Op::HasAny | Op::HasNone => {
            let list = raw
                .and_then(Value::as_array)
                .filter(|list| !list.is_empty() && list.len() <= MAX_LIST)
                .and_then(|list| {
                    list.iter()
                        .map(Scalar::from_json)
                        .collect::<Option<Vec<_>>>()
                });
            match list {
                Some(list) => Operand::List(list),
                None => {
                    problems.push(field_error(value_path, "INVALID_VALUE"));
                    return None;
                }
            }
        }
        Op::Lt | Op::Lte | Op::Gt | Op::Gte => match raw.and_then(Scalar::from_json) {
            Some(scalar @ (Scalar::Int(_) | Scalar::Text(_))) => Operand::One(scalar),
            _ => {
                problems.push(field_error(value_path, "INVALID_VALUE"));
                return None;
            }
        },
        Op::Eq | Op::Ne => match raw.and_then(Scalar::from_json) {
            Some(scalar) => Operand::One(scalar),
            None => {
                problems.push(field_error(value_path, "INVALID_VALUE"));
                return None;
            }
        },
    };
    Some(Leaf {
        source,
        key,
        op,
        value,
    })
}

/// `request.on_behalf`: true when the request was filed by someone other than the person it is for
/// (T-0236 G12). The engine sets it when it chooses a path; it is never stored with the request and
/// a module or form fact of that name is overwritten, so nobody can claim it.
pub const ON_BEHALF: &str = "on_behalf";

/// Facts the engine adds to every request when it chooses a path (not form fields, not module facts).
pub const SYSTEM_REQUEST_FACTS: &[&str] = &[ON_BEHALF];

/// The request facts a path condition reads: the stored ones plus the engine's own ([`ON_BEHALF`]).
pub fn selection_facts(request: &Facts, on_behalf: bool) -> Facts {
    let mut facts = request.clone();
    facts.insert(ON_BEHALF.to_owned(), Value::Bool(on_behalf));
    facts
}

/// Does a `request.*` leaf on a system fact compare it with a value of its type (a yes/no)?
pub fn system_fact_fits(leaf: &Leaf) -> bool {
    leaf.key == ON_BEHALF
        && match &leaf.value {
            Operand::None => true,
            Operand::One(value) => matches!(value, Scalar::Bool(_)),
            Operand::List(values) => values.iter().all(|value| matches!(value, Scalar::Bool(_))),
        }
}

/// `^[a-z][a-z0-9_]{0,62}$`
pub fn is_fact_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

/// Checks a facts object a module or client submits: ≤ 50 keys, snake_case keys, values text
/// (≤ 200 chars), integer or boolean (no floats, no nesting). Field errors name `facts.<key>`
/// only when the key itself is valid (a key is client text).
pub fn validate_facts(facts: &Facts) -> Result<(), AppError> {
    let mut problems = Vec::new();
    if facts.len() > MAX_FACTS {
        problems.push(field_error("facts", "TOO_MANY_FACTS"));
    }
    for (key, value) in facts {
        if !is_fact_key(key) {
            problems.push(field_error("facts", "INVALID_KEY"));
        } else if Scalar::from_json(value).is_none() {
            problems.push(field_error(format!("facts.{key}"), "INVALID_VALUE"));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn facts(value: Value) -> Facts {
        value.as_object().cloned().unwrap()
    }

    fn holds(condition: Value, request: Value, employee: Value) -> bool {
        Condition::parse(&condition)
            .unwrap()
            .matches(&facts(request), &facts(employee))
    }

    #[test]
    fn every_operator_on_integers_text_and_booleans() {
        let request = json!({"days": 5, "type": "annual", "paid": true});
        let cases = [
            (
                json!({"field": "request.days", "op": "eq", "value": 5}),
                true,
            ),
            (
                json!({"field": "request.days", "op": "ne", "value": 5}),
                false,
            ),
            (
                json!({"field": "request.days", "op": "lt", "value": 6}),
                true,
            ),
            (
                json!({"field": "request.days", "op": "lte", "value": 5}),
                true,
            ),
            (
                json!({"field": "request.days", "op": "gt", "value": 5}),
                false,
            ),
            (
                json!({"field": "request.days", "op": "gte", "value": 5}),
                true,
            ),
            (
                json!({"field": "request.type", "op": "in", "value": ["sick", "annual"]}),
                true,
            ),
            (
                json!({"field": "request.type", "op": "not_in", "value": ["sick"]}),
                true,
            ),
            (
                json!({"field": "request.type", "op": "lt", "value": "b"}),
                true,
            ),
            (
                json!({"field": "request.paid", "op": "eq", "value": true}),
                true,
            ),
            (
                json!({"field": "request.paid", "op": "ne", "value": true}),
                false,
            ),
            (json!({"field": "request.days", "op": "is_set"}), true),
            (
                json!({"field": "request.missing", "op": "is_not_set"}),
                true,
            ),
        ];
        for (condition, expected) in cases {
            assert_eq!(
                holds(condition.clone(), request.clone(), json!({})),
                expected,
                "{condition}"
            );
        }
    }

    #[test]
    fn a_missing_fact_or_a_type_mismatch_is_false_never_an_error() {
        let request = json!({"days": "five", "amount": 1.5});
        for condition in [
            json!({"field": "request.absent", "op": "eq", "value": 1}),
            json!({"field": "request.absent", "op": "not_in", "value": [1]}),
            json!({"field": "request.days", "op": "gt", "value": 1}),
            json!({"field": "request.amount", "op": "gt", "value": 1}),
        ] {
            assert!(
                !holds(condition.clone(), request.clone(), json!({})),
                "{condition}"
            );
        }
    }

    #[test]
    fn all_and_any_nest_and_employee_facts_are_separate() {
        let condition = json!({"all": [
            {"field": "request.amount_halalas", "op": "gt", "value": 500_000},
            {"any": [
                {"field": "employee.grade", "op": "in", "value": ["g7", "g8"]},
                {"field": "employee.is_saudi", "op": "eq", "value": true}
            ]}
        ]});
        assert!(holds(
            condition.clone(),
            json!({"amount_halalas": 600_000}),
            json!({"grade": "g8"})
        ));
        assert!(!holds(
            condition.clone(),
            json!({"amount_halalas": 600_000, "grade": "g8"}),
            json!({})
        ));
        assert!(!holds(
            condition,
            json!({"amount_halalas": 1}),
            json!({"grade": "g8"})
        ));
    }

    #[test]
    fn a_task_result_is_a_third_source_that_chains_may_not_name() {
        let condition = json!({"all": [
            {"field": "result.f1", "op": "eq", "value": true},
            {"field": "request.days", "op": "gte", "value": 10}
        ]});
        let refused = Condition::parse(&condition).unwrap_err();
        assert_eq!(refused.details[0].code, "RESULT_NOT_ALLOWED");
        let parsed = Condition::parse_with_result(&condition).unwrap();
        let (request, none) = (facts(json!({"days": 12, "f1": true})), Facts::new());
        assert!(parsed.matches_with_result(&request, &none, &facts(json!({"f1": true}))));
        assert!(!parsed.matches_with_result(&request, &none, &facts(json!({"f1": false}))));
        // The request's own `f1` is never read as the result.
        assert!(!parsed.matches(&request, &none));
    }

    #[test]
    fn invalid_conditions_are_refused_with_a_path() {
        let cases = [
            (json!("request.days > 5"), "condition"),
            (json!({"all": []}), "condition.all"),
            (
                json!({"all": [{"field": "x.days", "op": "eq", "value": 1}]}),
                "condition.all[0].field",
            ),
            (
                json!({"field": "request.days", "op": "matches", "value": ".*"}),
                "condition.op",
            ),
            (
                json!({"field": "request.days", "op": "eq", "value": 1.5}),
                "condition.value",
            ),
            (
                json!({"field": "request.days", "op": "eq", "value": {"$where": 1}}),
                "condition.value",
            ),
            (
                json!({"field": "request.days", "op": "gt", "value": true}),
                "condition.value",
            ),
            (
                json!({"field": "request.days", "op": "is_set", "value": 1}),
                "condition.value",
            ),
            (
                json!({"field": "request.days", "op": "in", "value": []}),
                "condition.value",
            ),
            (
                json!({"field": "request.days", "op": "eq", "value": 1, "code": "x"}),
                "condition",
            ),
            (json!({"all": [], "any": []}), "condition.all"),
        ];
        for (condition, path) in cases {
            let error = Condition::parse(&condition).unwrap_err();
            assert_eq!(error.details[0].field, path, "{condition}");
        }
    }

    #[test]
    fn depth_and_size_limits() {
        let leaf = json!({"field": "request.a", "op": "eq", "value": 1});
        let deep = json!({"all": [{"all": [{"all": [{"all": [leaf.clone()]}]}]}]});
        assert_eq!(
            Condition::parse(&deep).unwrap_err().details[0].code,
            "TOO_DEEP"
        );
        let wide = json!({"any": vec![leaf; MAX_LEAVES + 1]});
        assert_eq!(
            Condition::parse(&wide).unwrap_err().details[0].code,
            "TOO_MANY_LEAVES"
        );
    }

    #[test]
    fn facts_accept_only_flat_scalars_under_snake_case_keys() {
        assert!(
            validate_facts(&facts(json!({"days": 3, "type": "annual", "paid": false}))).is_ok()
        );
        for bad in [
            json!({"Days": 3}),
            json!({"days": 1.5}),
            json!({"days": [1]}),
            json!({"days": {"a": 1}}),
            json!({"days": "x".repeat(201)}),
        ] {
            assert!(validate_facts(&facts(bad.clone())).is_err(), "{bad}");
        }
    }

    #[test]
    fn filed_on_behalf_is_a_fact_the_engine_sets_and_nobody_claims() {
        let condition = json!({"field": "request.on_behalf", "op": "eq", "value": true});
        let parsed = Condition::parse(&condition).unwrap();
        let stored = facts(json!({"days": 3}));
        assert!(parsed.matches(&selection_facts(&stored, true), &Facts::new()));
        assert!(!parsed.matches(&selection_facts(&stored, false), &Facts::new()));
        // A form or module fact of that name cannot claim it.
        let claimed = facts(json!({"on_behalf": true}));
        assert!(!parsed.matches(&selection_facts(&claimed, false), &Facts::new()));
        // The stored facts are left as they were.
        assert_eq!(selection_facts(&stored, true).get("days"), Some(&json!(3)));
        assert!(!stored.contains_key(ON_BEHALF));
        let leaf = |value: Value| match Condition::parse(&value).unwrap() {
            Condition::Leaf(leaf) => leaf,
            _ => unreachable!(),
        };
        assert!(system_fact_fits(&leaf(condition)));
        assert!(system_fact_fits(&leaf(
            json!({"field": "request.on_behalf", "op": "is_set"})
        )));
        assert!(!system_fact_fits(&leaf(
            json!({"field": "request.on_behalf", "op": "eq", "value": 1})
        )));
        assert!(!system_fact_fits(&leaf(
            json!({"field": "request.days", "op": "eq", "value": true})
        )));
    }

    #[test]
    fn a_list_fact_has_any_or_none_of_a_list() {
        let employee = json!({"group_ids": ["a", "b"], "org_unit_ids": [], "org_unit_id": "a"});
        let cases = [
            (
                json!({"field": "employee.group_ids", "op": "has_any", "value": ["b", "z"]}),
                true,
            ),
            (
                json!({"field": "employee.group_ids", "op": "has_any", "value": ["z"]}),
                false,
            ),
            (
                json!({"field": "employee.group_ids", "op": "has_none", "value": ["z"]}),
                true,
            ),
            (
                json!({"field": "employee.group_ids", "op": "has_none", "value": ["a"]}),
                false,
            ),
            (json!({"field": "employee.group_ids", "op": "is_set"}), true),
            // An empty list: nothing to have, not set.
            (
                json!({"field": "employee.org_unit_ids", "op": "has_any", "value": ["a"]}),
                false,
            ),
            (
                json!({"field": "employee.org_unit_ids", "op": "has_none", "value": ["a"]}),
                true,
            ),
            (
                json!({"field": "employee.org_unit_ids", "op": "is_set"}),
                false,
            ),
            (
                json!({"field": "employee.org_unit_ids", "op": "is_not_set"}),
                true,
            ),
            // A missing fact is false, also for has_none.
            (
                json!({"field": "employee.nothing", "op": "has_none", "value": ["a"]}),
                false,
            ),
            // Type mismatches: a list operator on one value, a value operator on a list.
            (
                json!({"field": "employee.org_unit_id", "op": "has_any", "value": ["a"]}),
                false,
            ),
            (
                json!({"field": "employee.group_ids", "op": "in", "value": ["a"]}),
                false,
            ),
            (
                json!({"field": "employee.group_ids", "op": "eq", "value": "a"}),
                false,
            ),
        ];
        for (condition, expected) in cases {
            assert_eq!(
                holds(condition.clone(), json!({}), employee.clone()),
                expected,
                "{condition}"
            );
        }
    }
}
