//! The rule in words.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::parts::{Part, TextValue, Variable};

/// What an item is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemName {
    pub ar: String,
    pub en: String,
}

/// A formula as people read it, in both languages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = FormulaSentence))]
pub struct Sentence {
    pub ar: String,
    pub en: String,
}

/// It says what stands there, also for a formula that is not finished or not valid: an unknown word is shown as it is sent.
/// `own`: the item whose formula this is; its name then means the amount entered for the employee.
pub fn sentence(parts: &[Part], own: &str, names: &BTreeMap<String, ItemName>) -> Sentence {
    Sentence {
        ar: in_language(parts, |part| word(part, own, names).0, "،"),
        en: in_language(parts, |part| word(part, own, names).1, ","),
    }
}

fn in_language(parts: &[Part], word: impl Fn(&Part) -> String, comma: &str) -> String {
    let mut text = String::new();
    for (at, part) in parts.iter().enumerate() {
        let before = at.checked_sub(1).map(|before| &parts[before]);
        // No space at the start, inside a bracket, before a comma, between a function and its bracket.
        let joined = matches!(part, Part::Close | Part::Comma)
            || matches!(before, None | Some(Part::Open | Part::Function { .. }));
        if !joined {
            text.push(' ');
        }
        match part {
            Part::Comma => text.push_str(comma),
            part => text.push_str(&word(part)),
        }
    }
    text
}

fn word(part: &Part, own: &str, names: &BTreeMap<String, ItemName>) -> (String, String) {
    let both = |(ar, en): (&str, &str)| (ar.to_owned(), en.to_owned());
    let same = |text: &str| both((text, text));
    match part {
        Part::Item { code } if code == own => both(Variable::FixedAmount.names()),
        Part::Item { code } => names
            .get(code)
            .map_or_else(|| same(code), |name| (name.ar.clone(), name.en.clone())),
        Part::Variable { key } => {
            Variable::from_key(key).map_or_else(|| same(key), |variable| both(variable.names()))
        }
        Part::Text { value } => {
            TextValue::from_key(value).map_or_else(|| same(value), |text| both(text.names()))
        }
        Part::Number { value } => same(value),
        Part::Boolean { value: true } => both(("صحيح", "TRUE")),
        Part::Boolean { value: false } => both(("خطأ", "FALSE")),
        Part::Operator { name } => same(name.sign()),
        Part::Open => same("("),
        Part::Close => same(")"),
        Part::Comma => same(","),
        Part::Function { name } => both(name.names()),
    }
}
