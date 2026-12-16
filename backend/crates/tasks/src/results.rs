//! What a task gives back (card T-0199): the fields a template or a rule line asks for, and the
//! answers of the person who closes the task. The fields, their rules and their errors are those of
//! the request forms (`approvals::form`); here they are named `result_fields` / `result`. Nothing in
//! this module logs an answer.

use approvals::form::{Answers, FieldType, FormField, KeyBook};
use chrono::NaiveDate;
use kernel::{AppError, FieldError};
use serde_json::Value;

use crate::{field_error, invalid};

/// Fields of one task.
pub(crate) const FIELDS_MAX: usize = 10;
/// Serialized fields of one task, bytes (the DB CHECK allows twice this).
const FIELDS_BYTES: usize = 32 * 1024;

/// Checks and normalizes the result fields sent under `field`: keys and option codes are the
/// client's (`f1`, `o1`, so a condition in the same save can name them) or given here. EMPLOYEE is
/// not allowed yet (it needs the org scope check of a request), nor ATTACHMENT (the files of a task's
/// result are slice 5 of T-0199).
pub(crate) fn clean_fields(
    input: &[FormField],
    field: &str,
    problems: &mut Vec<FieldError>,
) -> Vec<FormField> {
    if input.is_empty() {
        return Vec::new();
    }
    if input.len() > FIELDS_MAX {
        problems.push(field_error(field, "TOO_MANY"));
        return Vec::new();
    }
    let before = problems.len();
    for (index, one) in input.iter().enumerate() {
        if matches!(one.field_type, FieldType::Employee | FieldType::Attachment) {
            problems.push(field_error(
                format!("{field}[{index}].field_type"),
                "NOT_ALLOWED",
            ));
        }
        if one
            .key
            .as_deref()
            .is_some_and(|key| !approvals::form::is_field_key(key))
        {
            problems.push(field_error(
                format!("{field}[{index}].key"),
                "INVALID_VALUE",
            ));
        }
    }
    if problems.len() > before {
        return Vec::new();
    }
    match approvals::form::normalize_fields(input, &KeyBook::from_versions([input])) {
        Ok(fields) => {
            let bytes = serde_json::to_vec(&fields).map_or(usize::MAX, |json| json.len());
            if bytes > FIELDS_BYTES {
                problems.push(field_error(field, "TOO_LARGE"));
            }
            fields
        }
        Err(error) => {
            problems.extend(error.details.into_iter().map(|detail| FieldError {
                field: renamed(&detail.field, "fields", field),
                code: detail.code,
            }));
            Vec::new()
        }
    }
}

/// The checked answers of a task that asks for `fields`, on the company's civil date `today`. 422 on
/// `result` / `result.f1`; a task that asks for nothing takes no result.
pub(crate) fn answers(
    fields: &[FormField],
    given: Option<&Value>,
    today: NaiveDate,
) -> Result<Option<Answers>, AppError> {
    if fields.is_empty() {
        return match given {
            None | Some(Value::Null) => Ok(None),
            Some(_) => Err(invalid("result", "NOT_ALLOWED")),
        };
    }
    approvals::form::validate_answers(fields, given, today)
        .map(Some)
        .map_err(|details| {
            AppError::validation(
                details
                    .into_iter()
                    .map(|detail| FieldError {
                        field: renamed(&detail.field, "answers", "result"),
                        code: detail.code,
                    })
                    .collect(),
            )
        })
}

/// `answers.f1` → `result.f1`; a path that does not start with `from` is kept.
fn renamed(path: &str, from: &str, to: &str) -> String {
    path.strip_prefix(from)
        .map_or_else(|| path.to_owned(), |rest| format!("{to}{rest}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn fields(value: Value) -> Vec<FormField> {
        serde_json::from_value(value).unwrap()
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 16).unwrap()
    }

    #[test]
    fn the_client_may_name_keys_and_options_and_the_rest_is_numbered_after_them() {
        let mut problems = Vec::new();
        let clean = clean_fields(
            &fields(json!([
                {"key": "f3", "field_type": "SINGLE_CHOICE", "label_ar": "الحالة", "label_en": "State", "options": [
                    {"code": "o1", "label_ar": "سليم", "label_en": "Good"},
                    {"code": "o2", "label_ar": "تالف", "label_en": "Damaged"}]},
                {"field_type": "YES_NO", "label_ar": "تم", "label_en": "Done"}
            ])),
            "lines[0].result_fields",
            &mut problems,
        );
        assert_eq!(problems, vec![]);
        assert_eq!(clean[0].key(), "f3");
        assert_eq!(clean[0].options[1].code.as_deref(), Some("o2"));
        assert_eq!(clean[1].key(), "f4");
    }

    #[test]
    fn wrong_fields_are_refused_with_their_path() {
        let cases = [
            (
                json!([{"field_type": "EMPLOYEE", "label_ar": "س", "label_en": "x"}]),
                "r[0].field_type",
                "NOT_ALLOWED",
            ),
            (
                json!([{"key": "salary", "field_type": "NUMBER", "label_ar": "س", "label_en": "x"}]),
                "r[0].key",
                "INVALID_VALUE",
            ),
            (
                json!([{"key": "", "field_type": "NUMBER", "label_ar": "س", "label_en": "x"}]),
                "r[0].key",
                "INVALID_VALUE",
            ),
            (
                json!([{"field_type": "NUMBER", "label_ar": "", "label_en": "x"}]),
                "r[0].label_ar",
                "INVALID_VALUE",
            ),
        ];
        for (input, path, code) in cases {
            let mut problems = Vec::new();
            clean_fields(&fields(input), "r", &mut problems);
            assert_eq!(problems, vec![field_error(path, code)]);
        }
        let one = json!({"field_type": "YES_NO", "label_ar": "س", "label_en": "x"});
        let mut problems = Vec::new();
        clean_fields(
            &fields(json!(vec![one; FIELDS_MAX + 1])),
            "r",
            &mut problems,
        );
        assert_eq!(problems, vec![field_error("r", "TOO_MANY")]);
    }

    #[test]
    fn answers_are_named_result_and_only_asked_tasks_take_them() {
        let asked = fields(json!([
            {"key": "f1", "field_type": "YES_NO", "label_ar": "س", "label_en": "x", "required": true}
        ]));
        let missing = answers(&asked, None, today()).unwrap_err();
        assert_eq!(missing.details, vec![field_error("result.f1", "REQUIRED")]);
        let wrong = answers(&asked, Some(&json!({"f1": "yes"})), today()).unwrap_err();
        assert_eq!(
            wrong.details,
            vec![field_error("result.f1", "INVALID_VALUE")]
        );
        let good = answers(&asked, Some(&json!({"f1": false})), today())
            .unwrap()
            .unwrap();
        assert_eq!(good.facts.get("f1"), Some(&json!(false)));
        assert!(answers(&[], None, today()).unwrap().is_none());
        let unasked = answers(&[], Some(&json!({"f1": true})), today()).unwrap_err();
        assert_eq!(unasked.details, vec![field_error("result", "NOT_ALLOWED")]);
    }
}
