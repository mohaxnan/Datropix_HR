//! Starter templates of the request designer (card T-0147, spec 10 §8.4): data, editable after
//! creation. Field keys come out as `f1`, `f2` … in the order below, so the chain conditions here
//! name them directly. There is no payroll-officer default role yet (custom roles, T-0145): the
//! expense claim's finance step uses `hr_officer`; the company changes it in the designer.

use serde_json::json;

use crate::chain::{OnTimeout, StepActor, StepSpec};
use crate::config::{ChainInput, RequestCategory, RequestTemplate, Settings, Source};
use crate::form::{FieldOption, FieldType, FormField};

/// 1,000.00 SAR in halalas: the expense claim's extra HR step starts above it.
pub const EXPENSE_HR_THRESHOLD_HALALAS: i64 = 100_000;

pub(crate) fn starter(template: RequestTemplate) -> Source {
    let (category, description_ar, description_en, fields, chains) = match template {
        RequestTemplate::GeneralHr => (
            RequestCategory::People,
            "لأي طلب غير مدرج في الأنواع الأخرى.",
            "For any request not listed elsewhere.",
            vec![
                choice(
                    "الموضوع",
                    "Subject",
                    true,
                    &[
                        ("استفسار", "Inquiry"),
                        ("تعديل بيانات", "Data change"),
                        ("شكوى", "Complaint"),
                        ("أخرى", "Other"),
                    ],
                ),
                long_text("التفاصيل", "Details", true),
            ],
            // The path is the fallback itself: the HR admin role.
            Vec::new(),
        ),
        RequestTemplate::ExpenseClaim => (
            RequestCategory::Finance,
            "استرداد مصروف دفعته عن العمل.",
            "Get back an expense you paid for work.",
            vec![
                choice(
                    "نوع المصروف",
                    "Expense type",
                    true,
                    &[
                        ("سفر", "Travel"),
                        ("مواصلات", "Transport"),
                        ("ضيافة", "Hospitality"),
                        ("أخرى", "Other"),
                    ],
                ),
                FormField {
                    min: Some(1),
                    ..base(FieldType::Amount, "المبلغ", "Amount", true)
                },
                FormField {
                    max_days_from_today: Some(0),
                    ..base(FieldType::Date, "تاريخ المصروف", "Expense date", true)
                },
                long_text("التفاصيل", "Details", false),
            ],
            vec![
                chain(
                    "Manager, then finance",
                    0,
                    None,
                    vec![manager(), role("hr_officer")],
                ),
                chain(
                    "Above 1,000.00 SAR",
                    100,
                    Some(
                        json!({"field": "request.f2", "op": "gt", "value": EXPENSE_HR_THRESHOLD_HALALAS}),
                    ),
                    vec![manager(), role("hr_officer"), role("hr_admin")],
                ),
            ],
        ),
        RequestTemplate::ShiftChange => (
            RequestCategory::Time,
            "طلب العمل بدوام مختلف لفترة محددة.",
            "Ask to work a different shift for a period.",
            vec![
                FormField {
                    max_days: Some(90),
                    ..base(FieldType::DateRange, "الفترة", "Period", true)
                },
                choice(
                    "الدوام المطلوب",
                    "Requested shift",
                    false,
                    &[
                        ("صباحي", "Morning"),
                        ("مسائي", "Evening"),
                        ("ليلي", "Night"),
                        ("مرن", "Flexible"),
                    ],
                ),
                long_text("السبب", "Reason", true),
            ],
            vec![chain("Direct manager", 0, None, vec![manager()])],
        ),
        RequestTemplate::Training => (
            RequestCategory::People,
            "طلب حضور برنامج تدريبي.",
            "Ask to attend a training program.",
            vec![
                FormField {
                    max_length: Some(200),
                    ..base(FieldType::ShortText, "اسم البرنامج", "Program name", true)
                },
                base(FieldType::DateRange, "الفترة", "Period", true),
                base(
                    FieldType::Amount,
                    "التكلفة التقديرية",
                    "Estimated cost",
                    false,
                ),
                long_text("مبرر الطلب", "Justification", true),
            ],
            vec![chain(
                "Manager, then HR",
                0,
                None,
                vec![manager(), role("hr_admin")],
            )],
        ),
    };
    Source {
        category,
        description_ar: Some(description_ar.to_owned()),
        description_en: Some(description_en.to_owned()),
        settings: Settings::default(),
        fields,
        chains,
    }
}

fn base(field_type: FieldType, label_ar: &str, label_en: &str, required: bool) -> FormField {
    FormField {
        key: None,
        field_type,
        label_ar: label_ar.to_owned(),
        label_en: label_en.to_owned(),
        help_ar: None,
        help_en: None,
        required,
        max_length: None,
        min: None,
        max: None,
        decimals: None,
        min_days_from_today: None,
        max_days_from_today: None,
        max_days: None,
        options: Vec::new(),
        min_picks: None,
        max_picks: None,
        max_files: None,
        display: None,
        default_yes: None,
        employee_scope: None,
        show_if: None,
        show_in_tasks: false,
    }
}

fn long_text(label_ar: &str, label_en: &str, required: bool) -> FormField {
    base(FieldType::LongText, label_ar, label_en, required)
}

fn choice(label_ar: &str, label_en: &str, required: bool, options: &[(&str, &str)]) -> FormField {
    FormField {
        options: options
            .iter()
            .map(|(ar, en)| FieldOption {
                code: None,
                label_ar: (*ar).to_owned(),
                label_en: (*en).to_owned(),
            })
            .collect(),
        ..base(FieldType::SingleChoice, label_ar, label_en, required)
    }
}

fn chain(
    name: &str,
    priority: i32,
    condition: Option<serde_json::Value>,
    steps: Vec<StepSpec>,
) -> ChainInput {
    ChainInput {
        name: name.to_owned(),
        priority,
        condition,
        steps,
        active: true,
        after_actions: None,
    }
}

fn manager() -> StepSpec {
    StepSpec {
        actor: StepActor::DirectManager,
        membership_id: None,
        role_code: None,
        manager_level: Some(1),
        sla_days: 3,
        on_timeout: OnTimeout::Escalate,
        if_no_actor: None,
        reassign_to_membership_id: None,
    }
}

fn role(code: &str) -> StepSpec {
    StepSpec {
        actor: StepActor::Role,
        membership_id: None,
        role_code: Some(code.to_owned()),
        manager_level: None,
        sla_days: 3,
        on_timeout: OnTimeout::Escalate,
        if_no_actor: None,
        reassign_to_membership_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::condition::Condition;
    use crate::form::{KeyBook, normalize_fields};

    #[test]
    fn every_template_is_valid_and_its_conditions_name_its_fields() {
        for template in [
            RequestTemplate::GeneralHr,
            RequestTemplate::ExpenseClaim,
            RequestTemplate::ShiftChange,
            RequestTemplate::Training,
        ] {
            let source = starter(template);
            let fields = normalize_fields(&source.fields, &KeyBook::default()).unwrap();
            for chain in &source.chains {
                crate::chain::validate_steps(&chain.steps).unwrap();
                if let Some(condition) = &chain.condition {
                    Condition::parse(condition).unwrap();
                }
            }
            if template == RequestTemplate::ExpenseClaim {
                assert_eq!(fields[1].key(), "f2");
                assert_eq!(fields[1].field_type, FieldType::Amount);
            }
        }
    }
}
