//! What a condition may ask about a request (T-0199 W3): the facts the built-in types carry and the
//! form fields of every type. A name nothing carries would be saved and then never be true.

use std::collections::BTreeMap;

use db::TenantTx;
use kernel::AppError;
use serde_json::Value;

use crate::condition::{Condition, Source};
use crate::form::{self, FormField};
use crate::query_failed;

/// The hand list before T-0234 slice 1: (type code, owning module, the facts its module sends). Kept
/// until the old lists are gone everywhere: the descriptors ([`crate::kinds`], `condition_facts`) must
/// give the same answers. The api test `the_builtin_request_fact_check_lists_only_what_differs` holds
/// real requests against the descriptors.
#[cfg(test)]
const OLD_BUILTIN: &[(&str, &str, &[&str])] = &[
    ("leave", "leave", &["leave_type_code", "days"]),
    (
        "leave_change",
        "leave_change",
        &[
            "leave_request_id",
            "kind",
            "leave_type_code",
            "days",
            "start_date",
            "end_date_before",
            "end_date_after",
            "return_date",
            "pay_may_differ",
        ],
    ),
    (
        "loan",
        "loans",
        &[
            "kind",
            "principal",
            "installment_count",
            "monthly_amount",
            "first_month",
            "installment_share_bp",
            "installment_share_band",
            "warnings",
        ],
    ),
    (
        "loan_change",
        "loans",
        &[
            "kind",
            "loan_id",
            "months",
            "postponed_amount",
            "from_month",
            "last_month",
            "installment_count",
            "monthly_amount",
            "settle_amount",
            "effect",
            "intended_on",
        ],
    ),
    ("letter", "letters", &["letter_type", "language"]),
    ("attendance_correction", "time", &["work_date"]),
    (
        "short_absence",
        "time",
        &[
            "work_date",
            "from_time",
            "to_time",
            "minutes",
            "month_minutes",
            "limit_minutes",
        ],
    ),
    (
        "overtime_request",
        "time",
        &["work_date", "minutes", "worked_minutes"],
    ),
    ("time.device_binding", "time", &["platform", "label"]),
    (
        "attendance_review",
        "time",
        &[
            "month",
            "legal_entity_name_ar",
            "legal_entity_name_en",
            "employee_count",
            "pay_group_name_ar",
            "pay_group_name_en",
            "left_out",
            "days_with_punches",
        ],
    ),
    (
        "discipline_penalty",
        "discipline",
        &[
            "violation_code",
            "occurrence",
            "penalty_kind",
            "deduction_amount",
        ],
    ),
    (
        "violation_report",
        "discipline",
        &["violation_code", "severity"],
    ),
    ("custody_request", "custody", &["kind", "category"]),
    (
        "resignation",
        "exit",
        &[
            "last_working_day",
            "notice_required_days",
            "notice_given_days",
            "notice_shortfall_days",
        ],
    ),
    (
        "eos_settlement",
        "eos",
        &[
            "termination_type",
            "service_days",
            "net_amount",
            "award_below_calculated",
            "leave_below_calculated",
            "award_calculated",
            "award_edited",
            "leave_calculated",
            "leave_edited",
            "settlement_additions",
            "settlement_additions_outside",
            "settlement_deductions",
            "attendance_to_pay",
            "attendance_to_take",
            "attendance_days_left_out",
            "attendance_left_out_to_pay",
            "attendance_left_out_to_take",
            "salary_to_pay",
            "salary_to_take",
            "salary_months_left_out",
            "salary_months_skipped",
            "sheet_days_left_out",
            "sheet_overtime_unpaid_minutes",
            "award_by_formula",
            "award_raised_to_rules",
            "leave_by_formula",
            "leave_raised_to_rules",
            "compensation_by_formula",
            "compensation_raised_to_rules",
            "formulas_not_worked_out",
            "earlier_months_paid_less",
            "earlier_months_in_settlement",
            "earlier_months_paid_outside",
        ],
    ),
    (
        "business_trip",
        "payroll",
        &["city", "first_day", "last_day", "days", "allowances"],
    ),
    (
        "flight_ticket",
        "payroll",
        &[
            "ticket_year",
            "ticket_count",
            "family_members",
            "hire_date",
            "ticket_paid_this_year",
        ],
    ),
    (
        "payroll_run",
        "payroll",
        &[
            "month",
            "legal_entity_name_ar",
            "legal_entity_name_en",
            "employee_count",
            "gross_total",
            "deduction_total",
            "net_total",
            "left_out_people",
            "paid_net_total",
            "earlier_salary_people",
            "earlier_salary_total",
            "above_half_count",
            "above_half_total",
            "outside_run_people",
            "outside_run_total",
            "outside_run_excess_people",
            "outside_run_excess",
            "attendance_left_out_people",
            "attendance_left_out_days",
            "attendance_unconfirmed_people",
            "attendance_unconfirmed_sheets",
            "attendance_unconfirmed_overtime_minutes",
            "raises_without_past_count",
        ],
    ),
];

/// The facts the module of the built-in type `code` sends; `None` for any other type.
pub fn builtin_facts(code: &str) -> Option<&'static [&'static str]> {
    crate::kinds::kind(code).map(|kind| kind.condition_facts)
}

/// The module that owns type `code` (`None` = a company type, or no such type). A built-in type that
/// this company has not used yet has no row and is known all the same.
pub async fn module_of_type(tx: &mut TenantTx, code: &str) -> Result<Option<String>, AppError> {
    let stored: Option<Option<String>> = sqlx::query_scalar(
        "SELECT module FROM approval_request_types WHERE tenant_id = $1 AND code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read request type module"))?;
    Ok(stored.unwrap_or_else(|| crate::kinds::kind(code).map(|kind| kind.module.to_owned())))
}

/// The `request.*` names of some request types together.
#[derive(Debug, Default)]
pub struct RequestNames {
    facts: Vec<&'static str>,
    /// Every version of every form.
    forms: Vec<Vec<FormField>>,
    /// A company type without a form: its requests carry whatever names the requester sends.
    any: bool,
}

impl RequestNames {
    /// The names of the types `codes` (empty = every type), of `module` alone when it is given.
    pub async fn load(
        tx: &mut TenantTx,
        codes: &[String],
        module: Option<&str>,
    ) -> Result<RequestNames, AppError> {
        let rows: Vec<(String, Option<String>, Value)> = sqlx::query_as(
            "SELECT t.code, t.module, coalesce(jsonb_agg(v.fields) FILTER (WHERE v.id IS NOT NULL), '[]') \
             FROM approval_request_types t \
             LEFT JOIN approval_form_versions v ON v.tenant_id = t.tenant_id AND v.request_type_id = t.id \
             WHERE t.tenant_id = $1 AND (cardinality($2::text[]) = 0 OR t.code = ANY($2)) \
             GROUP BY t.id, t.code, t.module",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(codes)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read request names"))?;
        let mut types: BTreeMap<String, (Option<String>, Vec<Vec<FormField>>)> =
            crate::kinds::REQUEST_KINDS
                .iter()
                .filter(|kind| codes.is_empty() || codes.iter().any(|one| one == kind.code))
                .map(|kind| {
                    let module = Some(kind.module.to_owned());
                    (kind.code.to_owned(), (module, Vec::new()))
                })
                .collect();
        for (code, module, forms) in rows {
            let forms = serde_json::from_value(forms).map_err(|_| AppError::internal())?;
            types.insert(code, (module, forms));
        }
        let mut names = RequestNames::default();
        for (code, (owner, forms)) in types {
            if module.is_some() && owner.as_deref() != module {
                continue;
            }
            match builtin_facts(&code) {
                Some(facts) => names.facts.extend(facts),
                None if owner.is_some() || forms.iter().all(Vec::is_empty) => names.any = true,
                None => {}
            }
            names.forms.extend(forms);
        }
        Ok(names)
    }

    /// Does one of these types carry every `request.*` name of `condition`? A form field must also be
    /// one a condition can read, with an existing option.
    pub fn fit(&self, condition: &Condition) -> bool {
        match condition {
            Condition::All(items) | Condition::Any(items) => {
                items.iter().all(|item| self.fit(item))
            }
            Condition::Leaf(leaf) if leaf.source == Source::Request && !self.any => {
                if crate::condition::SYSTEM_REQUEST_FACTS.contains(&leaf.key.as_str()) {
                    // The engine's own fact (T-0236 G12): every type has it.
                    crate::condition::system_fact_fits(leaf)
                } else if form::is_field_key(&leaf.key) {
                    self.forms.iter().any(|fields| {
                        crate::designer::source_fits(condition, Source::Request, fields, true)
                    })
                } else {
                    self.facts.contains(&leaf.key.as_str())
                }
            }
            Condition::Leaf(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_builtin_type_names_its_facts() {
        for code in crate::kinds::codes() {
            assert!(builtin_facts(code).is_some(), "{code}");
        }
        assert_eq!(builtin_facts("custody"), None);
    }

    /// T-0234: the descriptors give the answers of the old hand list (code, module, facts).
    #[test]
    fn the_descriptors_answer_as_the_old_list() {
        assert_eq!(OLD_BUILTIN.len(), crate::kinds::REQUEST_KINDS.len());
        for (code, module, facts) in OLD_BUILTIN {
            let kind = crate::kinds::kind(code).unwrap();
            assert_eq!(kind.module, *module, "{code}");
            assert_eq!(builtin_facts(code), Some(*facts), "{code}");
        }
    }

    #[test]
    fn a_name_that_no_type_carries_does_not_fit() {
        let form: Vec<FormField> = serde_json::from_value(json!([
            {"key": "f1", "field_type": "YES_NO", "label_ar": "س", "label_en": "x"},
            {"key": "f2", "field_type": "LONG_TEXT", "label_ar": "ص", "label_en": "y"}
        ]))
        .unwrap();
        let mut names = RequestNames {
            facts: vec!["days"],
            forms: vec![form],
            any: false,
        };
        let fits = |names: &RequestNames, field: &str, value: Value| {
            let leaf = json!({"field": field, "op": "eq", "value": value});
            names.fit(&Condition::parse(&json!({"any": [leaf]})).unwrap())
        };
        assert!(fits(&names, "request.days", json!(3)));
        assert!(fits(&names, "request.f1", json!(true)));
        assert!(fits(&names, "employee.grade", json!("g7")));
        // Misspelled, of another type, not in the form, a wrong value, free text.
        assert!(!fits(&names, "request.dayz", json!(3)));
        assert!(!fits(&names, "request.principal", json!(3)));
        assert!(!fits(&names, "request.f9", json!(true)));
        assert!(!fits(&names, "request.f1", json!("yes")));
        assert!(!fits(&names, "request.f2", json!("x")));
        names.any = true;
        assert!(fits(&names, "request.dayz", json!(3)));
    }
}
