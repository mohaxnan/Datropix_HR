//! What somebody who does a task for a request may read of it (card T-0230). A rule gave him the task
//! ("is the equipment in stock?"), but the request itself is out of his reach: he is no approver and
//! does not read the requests of that person.
//!
//! He gets what the work needs and nothing that is nobody's business:
//! - a request type of the company: the answers of its form to numbers, days, choices and yes / no. A free
//!   text can hold anything, so it is shown only when HR allowed it on that question
//!   ([`FormField::show_in_tasks`]). Never an amount, a file or a person;
//! - a built-in type: only the facts named in [`SHOWN`]. Of a leave the days, never its type (a sick
//!   leave would tell) and no answer; of loans, penalties, end of service and pay nothing at all.
//!
//! No permission check here: the tasks module has decided that the reader does this task, and that a rule
//! (not a person) tied it to the request.

use db::TenantTx;
use kernel::AppError;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::engine;
use crate::form::{FieldType, FormField};
use crate::requests::{RequestDetail, answers_of, to_api};

/// (built-in type, the facts that are shown). A type that is not here shows nothing.
const SHOWN: &[(&str, &[&str])] = &[
    ("leave", &["days"]),
    (
        "leave_change",
        &[
            "kind",
            "days",
            "start_date",
            "end_date_before",
            "end_date_after",
            "return_date",
        ],
    ),
    ("attendance_correction", &["work_date"]),
    ("short_absence", &["work_date", "from_time", "to_time"]),
    ("overtime_request", &["work_date", "minutes"]),
    ("custody_request", &["kind", "category"]),
    ("business_trip", &["city", "first_day", "last_day"]),
    ("flight_ticket", &["ticket_year", "ticket_count"]),
    ("letter", &["letter_type", "language"]),
    (
        "payroll_run",
        &["month", "legal_entity_name_ar", "legal_entity_name_en"],
    ),
];

/// The request reduced to what may be read, with the names of its type.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestBrief {
    /// No history, no steps, no names; only the facts, fields and answers of the module docs.
    pub detail: RequestDetail,
    pub type_name_ar: String,
    pub type_name_en: String,
}

/// The brief of request `id`; `None` for an unknown one and for a type that shows nothing.
pub async fn of(tx: &mut TenantTx, id: Uuid) -> Result<Option<RequestBrief>, AppError> {
    let Some(request) = engine::load(tx, id, false).await? else {
        return Ok(None);
    };
    let of_company = request.module.is_none();
    let Some(shown) = shown_facts(&request.type_code, of_company) else {
        return Ok(None);
    };
    let Some(kind) = crate::config::find_type(tx, request.request_type_id).await? else {
        return Ok(None);
    };
    let mut view = to_api(&request);
    view.facts = Value::Object(
        request
            .facts
            .iter()
            .filter(|(key, _)| shown.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    );
    let (form_fields, answers) = match request.form_version {
        Some(version) if of_company => {
            let fields = crate::designer::fields_of(tx, request.request_type_id, version).await?;
            readable(fields, answers_of(tx, id).await?)
        }
        _ => (Vec::new(), None),
    };
    Ok(Some(RequestBrief {
        detail: RequestDetail {
            request: view,
            steps: Vec::new(),
            history: Vec::new(),
            form_version: request.form_version,
            answers,
            form_fields,
            facts_withheld: false,
            can_decide: false,
            can_approve: false,
            last_reminded_at: None,
            can_remind: false,
            requester_work: None,
            can_act_for: false,
            can_return: false,
            can_cancel: false,
            can_resubmit: false,
        },
        type_name_ar: kind.name_ar,
        type_name_en: kind.name_en,
    }))
}

fn shown_facts(code: &str, of_company: bool) -> Option<&'static [&'static str]> {
    if of_company {
        return Some(&[]);
    }
    SHOWN
        .iter()
        .find(|(builtin, _)| *builtin == code)
        .map(|(_, facts)| *facts)
}

/// The fields that may be read, and the answers to them alone.
fn readable(fields: Vec<FormField>, answers: Option<Value>) -> (Vec<FormField>, Option<Value>) {
    let fields: Vec<FormField> = fields
        .into_iter()
        .filter(|field| match field.field_type {
            FieldType::ShortText | FieldType::LongText => field.show_in_tasks,
            FieldType::Number
            | FieldType::Date
            | FieldType::DateRange
            | FieldType::SingleChoice
            | FieldType::MultiChoice
            | FieldType::YesNo => true,
            FieldType::Amount | FieldType::Employee | FieldType::Attachment => false,
        })
        .collect();
    let answers = answers.and_then(|answers| match answers {
        Value::Object(all) => {
            let kept: Map<String, Value> = all
                .into_iter()
                .filter(|(key, _)| fields.iter().any(|field| field.key.as_ref() == Some(key)))
                .collect();
            Some(Value::Object(kept))
        }
        _ => None,
    });
    (fields, answers)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn texts_stay_out_unless_allowed_and_money_people_and_files_always() {
        let fields: Vec<FormField> = [
            ("f1", "SHORT_TEXT", true),
            ("f2", "LONG_TEXT", false),
            ("f3", "AMOUNT", true),
            ("f4", "EMPLOYEE", true),
            ("f5", "ATTACHMENT", true),
            ("f6", "YES_NO", false),
            ("f7", "SHORT_TEXT", false),
        ]
        .into_iter()
        .map(|(key, kind, allowed)| {
            serde_json::from_value(json!({"key": key, "field_type": kind, "label_ar": "س",
                "label_en": "x", "show_in_tasks": allowed}))
            .unwrap()
        })
        .collect();
        let answers = json!({"f1": "Synthetic ladder", "f2": "long", "f3": 5, "f4": "x", "f5": [],
            "f6": true, "f7": "private", "f9": "of no field"});
        let (fields, answers) = readable(fields, Some(answers));
        assert_eq!(fields.len(), 2);
        assert_eq!(answers, Some(json!({"f1": "Synthetic ladder", "f6": true})));
    }

    /// Never the type of a leave, never an amount; a new built-in type shows nothing until somebody
    /// decides.
    #[test]
    fn built_in_types_show_only_what_is_listed() {
        assert_eq!(shown_facts("leave", false), Some(&["days"][..]));
        for code in [
            "loan",
            "loan_change",
            "discipline_penalty",
            "violation_report",
            "eos_settlement",
            "new",
        ] {
            assert_eq!(shown_facts(code, false), None, "{code}");
        }
        for (code, facts) in SHOWN {
            let sent = crate::request_names::builtin_facts(code).unwrap();
            assert!(facts.iter().all(|fact| sent.contains(fact)), "{code}");
        }
        assert_eq!(shown_facts("equipment", true), Some(&[][..]));
    }
}
