//! The answers given with a letter request to the questions of its kind (card T-0176 S2, rule L1):
//! checked against the kind's `answer_fields`, stored as typed (a date as `YYYY-MM-DD`), and printed
//! as `{{request.<key>}}`. An answer is plain text all the way to the page (rule L7): it is never
//! scanned for placeholders and reaches Typst as a string.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::FieldError;

use crate::catalog::{DateStyle, format_styled};
use crate::kinds::{AnswerField, AnswerType};
use crate::{Language, field_error};

/// A TEXT answer is at most this many characters.
pub const MAX_TEXT_ANSWER: usize = 200;

/// The cleaned answers (trimmed; empty ones left out), or one field error per bad answer:
/// `answers.<key>` `UNKNOWN` (no such question), `REQUIRED`, `TOO_LONG`, `NOT_AN_OPTION`,
/// `INVALID_DATE`.
pub fn check(
    fields: &[AnswerField],
    given: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, Vec<FieldError>> {
    let name = |key: &str| format!("answers.{key}");
    let mut problems: Vec<FieldError> = given
        .keys()
        .filter(|key| !fields.iter().any(|question| &question.key == *key))
        // The key is the caller's text: name it only when it has the shape of a key.
        .map(|key| {
            if crate::kinds::is_answer_key(key) {
                field_error(name(key), "UNKNOWN")
            } else {
                field_error("answers", "UNKNOWN")
            }
        })
        .collect();
    let mut cleaned = BTreeMap::new();
    for question in fields {
        let answer = given
            .get(&question.key)
            .map(|answer| answer.trim())
            .filter(|answer| !answer.is_empty());
        let Some(answer) = answer else {
            if question.required {
                problems.push(field_error(name(&question.key), "REQUIRED"));
            }
            continue;
        };
        let problem = match question.answer_type {
            AnswerType::Text => (answer.chars().count() > MAX_TEXT_ANSWER).then_some("TOO_LONG"),
            AnswerType::Date => parse_date(answer).is_none().then_some("INVALID_DATE"),
            AnswerType::Choice => {
                (!question.options.iter().any(|option| option == answer)).then_some("NOT_AN_OPTION")
            }
        };
        match problem {
            Some(code) => problems.push(field_error(name(&question.key), code)),
            None => {
                cleaned.insert(question.key.clone(), answer.to_owned());
            }
        }
    }
    if problems.is_empty() {
        Ok(cleaned)
    } else {
        Err(problems)
    }
}

fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

/// (key, printed text) of every question: a date in `style` (already in force), anything else as
/// typed, an unanswered optional question as empty text.
pub fn printed(
    fields: &[AnswerField],
    answers: &BTreeMap<String, String>,
    style: DateStyle,
    language: Language,
) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|question| {
            let text = match (answers.get(&question.key), question.answer_type) {
                (Some(answer), AnswerType::Date) => match parse_date(answer) {
                    Some(day) => format_styled(day, style, language),
                    None => answer.clone(),
                },
                (Some(answer), _) => answer.clone(),
                (None, _) => String::new(),
            };
            (question.key.clone(), text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(key: &str, answer_type: AnswerType, required: bool) -> AnswerField {
        AnswerField {
            key: key.to_owned(),
            label_ar: "سؤال".to_owned(),
            label_en: "Question".to_owned(),
            answer_type,
            options: if answer_type == AnswerType::Choice {
                vec!["Riyadh".to_owned(), "Jeddah".to_owned()]
            } else {
                Vec::new()
            },
            required,
        }
    }

    fn given(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn codes(problems: Vec<FieldError>) -> Vec<(String, String)> {
        problems.into_iter().map(|p| (p.field, p.code)).collect()
    }

    #[test]
    fn answers_are_checked_against_the_questions() {
        let fields = [
            question("course", AnswerType::Text, true),
            question("starts", AnswerType::Date, false),
            question("city", AnswerType::Choice, false),
        ];
        assert_eq!(
            check(
                &fields,
                &given(&[
                    ("course", "  Rust  "),
                    ("starts", "2027-01-15"),
                    ("city", "Jeddah")
                ])
            )
            .unwrap(),
            given(&[
                ("course", "Rust"),
                ("starts", "2027-01-15"),
                ("city", "Jeddah")
            ])
        );
        // Optional questions may stay empty; an empty answer is not stored.
        assert_eq!(
            check(&fields, &given(&[("course", "Rust"), ("city", "  ")])).unwrap(),
            given(&[("course", "Rust")])
        );
        let long = "x".repeat(MAX_TEXT_ANSWER + 1);
        assert_eq!(
            codes(
                check(
                    &fields,
                    &given(&[
                        ("course", &long),
                        ("starts", "15/01/2027"),
                        ("city", "Dammam"),
                        ("other", "x"),
                        ("Bad Key {{x}}", "x"),
                    ])
                )
                .unwrap_err()
            ),
            vec![
                ("answers".to_owned(), "UNKNOWN".to_owned()),
                ("answers.other".to_owned(), "UNKNOWN".to_owned()),
                ("answers.course".to_owned(), "TOO_LONG".to_owned()),
                ("answers.starts".to_owned(), "INVALID_DATE".to_owned()),
                ("answers.city".to_owned(), "NOT_AN_OPTION".to_owned()),
            ]
        );
        assert_eq!(
            codes(check(&fields, &given(&[("course", " ")])).unwrap_err()),
            vec![("answers.course".to_owned(), "REQUIRED".to_owned())]
        );
        // A kind without questions takes no answers.
        assert_eq!(check(&[], &BTreeMap::new()).unwrap(), BTreeMap::new());
        assert!(check(&[], &given(&[("course", "x")])).is_err());
    }

    #[test]
    fn answers_print_as_typed_and_dates_in_the_kinds_style() {
        let fields = [
            question("course", AnswerType::Text, true),
            question("starts", AnswerType::Date, false),
            question("city", AnswerType::Choice, false),
        ];
        let answers = given(&[
            ("course", "{{salary.total}} #import"),
            ("starts", "2027-01-15"),
        ]);
        assert_eq!(
            printed(&fields, &answers, DateStyle::Gregorian, Language::En),
            vec![
                ("course".to_owned(), "{{salary.total}} #import".to_owned()),
                ("starts".to_owned(), "15/01/2027".to_owned()),
                ("city".to_owned(), String::new()),
            ]
        );
        let both = printed(&fields, &answers, DateStyle::Both, Language::En);
        assert!(both[1].1.starts_with("15/01/2027 ("));
        assert!(both[1].1.ends_with("AH)"));
    }
}
