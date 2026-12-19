//! Money request types (card T-0160, Owner rule): payroll, loans and end of service / final
//! settlement are confirmed by a person, never by the clock. This module is the ONE place that says
//! which built-in types move money.
//!
//! On such a type:
//! - no step may say AUTO_APPROVE, and the last step may not say AUTO_SKIP or `if_no_actor` SKIP
//!   (refused when a chain is saved, created with the type, or published);
//! - at run time a stored path that still says so (saved before this rule) is treated as ESCALATE:
//!   the request stays pending with a person and an audit row records it ([`crate::timeout`]).
//!
//! Every built-in type must be listed in exactly one of [`MONEY_TYPES`] / [`OTHER_BUILTIN_TYPES`]:
//! [`crate::config::ensure_builtin_type`] refuses an unlisted one, so a new module cannot forget to
//! decide.

use access::Permission;
use kernel::{AppError, FieldError};

use crate::chain::{IfNoActor, OnTimeout, StepSpec};
use crate::condition::Facts;
use crate::field_error;

/// The right that shows what a person is paid, owes or loses, and which facts of a built-in type
/// say it (T-0206).
pub struct PayFacts {
    pub permission: Permission,
    /// The module asks for a company-wide right (it has no reach inside the company).
    pub company_wide: bool,
    keys: &'static [&'static str],
}

impl PayFacts {
    /// Takes the amounts out of `facts`; true when there was one.
    pub fn take_from(&self, facts: &mut Facts) -> bool {
        let before = facts.len();
        facts.retain(|key, _| !self.keys.contains(&key.as_str()));
        facts.len() < before
    }
}

fn pay(permission: &'static str, company_wide: bool, keys: &'static [&'static str]) -> PayFacts {
    PayFacts {
        permission: Permission::new(permission),
        company_wide,
        keys,
    }
}

/// The pay facts of a built-in type; `None` when it has none. The codes are those of the owning modules: this crate is below them and cannot name their
/// constants. `the_rights_of_pay_facts_exist` (bins/api) holds them against the registry.
pub fn pay_facts(code: &str) -> Option<PayFacts> {
    Some(match code {
        "payroll_run" => pay(
            "payroll.run.read",
            true,
            &[
                "gross_total",
                "deduction_total",
                "net_total",
                "earlier_salary_total",
                "above_half_total",
            ],
        ),
        "eos_settlement" => pay("eos.settlement.read", true, &["net_amount"]),
        "loan" => pay(
            "loans.loan.read",
            false,
            &["principal", "installment_share_bp"],
        ),
        "loan_change" => pay(
            "loans.loan.read",
            false,
            &["postponed_amount", "monthly_amount", "settle_amount"],
        ),
        "discipline_penalty" => pay("discipline.violation.read", false, &["deduction_amount"]),
        _ => return None,
    })
}

/// Built-in request type codes whose approval moves money.
pub const MONEY_TYPES: &[&str] = &[
    // Payroll run confirmation (crate payroll).
    "payroll_run",
    // Employee loan / advance (crate loans).
    "loan",
    // Employee change to a loan: postpone / reschedule / early settlement (crate loans, T-0154).
    "loan_change",
    // End-of-service and final settlement confirmation (crate eos).
    "eos_settlement",
];

/// The owning modules of [`MONEY_TYPES`]: a type that names one of them is a money type too.
pub const MONEY_MODULES: &[&str] = &["payroll", "loans", "eos"];

/// Every other built-in request type code (no money moves on approval).
pub const OTHER_BUILTIN_TYPES: &[&str] = &[
    "leave",
    "attendance_correction",
    "short_absence",
    // Overtime asked for (crate attendance, T-0207): HR accepts the minutes on the sheet, approval pays nothing.
    "overtime_request",
    "letter",
    "discipline_penalty",
    // An employee's request for a custody item (crate custody, T-0154).
    "custody_request",
];

/// The field error code of a step choice a money type may not use.
pub const NOT_ALLOWED_FOR_MONEY: &str = "NOT_ALLOWED_FOR_MONEY";

/// Does approving a request of this type move money? By code or by owning module (strict: either).
pub fn is_money_type(code: &str, module: Option<&str>) -> bool {
    MONEY_TYPES.contains(&code) || module.is_some_and(|module| MONEY_MODULES.contains(&module))
}

/// Is `code` a built-in type that was classified (money or not)?
pub fn is_classified_builtin(code: &str) -> bool {
    MONEY_TYPES.contains(&code) || OTHER_BUILTIN_TYPES.contains(&code)
}

/// The step choices a money type may not use, as `steps[i].<field>` / NOT_ALLOWED_FOR_MONEY.
pub fn step_problems(steps: &[StepSpec]) -> Vec<FieldError> {
    let mut problems = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let last = i + 1 == steps.len();
        let auto = match step.on_timeout {
            OnTimeout::AutoApprove => true,
            OnTimeout::AutoSkip => last,
            OnTimeout::Escalate | OnTimeout::Delegate => false,
        };
        if auto {
            problems.push(refused(i, "on_timeout"));
        }
        if last && step.if_no_actor == Some(IfNoActor::Skip) {
            problems.push(refused(i, "if_no_actor"));
        }
    }
    problems
}

fn refused(index: usize, name: &str) -> FieldError {
    field_error(format!("steps[{index}].{name}"), NOT_ALLOWED_FOR_MONEY)
}

/// [`step_problems`] as a 400 when the type moves money; `Ok` otherwise.
pub fn check_steps(code: &str, module: Option<&str>, steps: &[StepSpec]) -> Result<(), AppError> {
    if !is_money_type(code, module) {
        return Ok(());
    }
    let problems = step_problems(steps);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// What the timeout job does with `on_timeout` of a step of a money type: AUTO_APPROVE anywhere and
/// AUTO_SKIP on the last step become ESCALATE (the request never reaches APPROVED by the clock).
/// `None` = keep the step's choice.
pub fn timeout_override(on_timeout: OnTimeout, last: bool) -> Option<OnTimeout> {
    match on_timeout {
        OnTimeout::AutoApprove => Some(OnTimeout::Escalate),
        OnTimeout::AutoSkip if last => Some(OnTimeout::Escalate),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::chain::StepActor;

    fn step(on_timeout: OnTimeout, if_no_actor: Option<IfNoActor>) -> StepSpec {
        StepSpec {
            actor: StepActor::Role,
            membership_id: None,
            role_code: Some("owner".into()),
            manager_level: None,
            sla_days: 2,
            on_timeout,
            if_no_actor,
        }
    }

    #[test]
    fn money_types_are_payroll_loans_and_end_of_service() {
        for code in ["payroll_run", "loan", "eos_settlement"] {
            assert!(is_money_type(code, None), "{code}");
        }
        for module in ["payroll", "loans", "eos"] {
            assert!(is_money_type("company_x", Some(module)), "{module}");
        }
        for code in OTHER_BUILTIN_TYPES {
            assert!(!is_money_type(code, None), "{code}");
        }
        assert!(!is_money_type("req_0001", None));
        // No code is in both lists.
        assert!(MONEY_TYPES.iter().all(|c| !OTHER_BUILTIN_TYPES.contains(c)));
    }

    #[test]
    fn money_steps_refuse_automatic_approval() {
        let ok = vec![
            step(OnTimeout::AutoSkip, Some(IfNoActor::Skip)),
            step(OnTimeout::Delegate, None),
            step(OnTimeout::Escalate, Some(IfNoActor::Escalate)),
        ];
        assert!(step_problems(&ok).is_empty());
        let bad = vec![
            step(OnTimeout::AutoApprove, None),
            step(OnTimeout::AutoSkip, Some(IfNoActor::Skip)),
        ];
        let fields: Vec<String> = step_problems(&bad).into_iter().map(|p| p.field).collect();
        assert_eq!(
            fields,
            [
                "steps[0].on_timeout",
                "steps[1].on_timeout",
                "steps[1].if_no_actor"
            ]
        );
        assert!(check_steps("loan", None, &bad).is_err());
        assert!(check_steps("leave", Some("leave"), &bad).is_ok());
    }

    #[test]
    fn stored_paths_escalate_instead_of_approving() {
        assert_eq!(
            timeout_override(OnTimeout::AutoApprove, false),
            Some(OnTimeout::Escalate)
        );
        assert_eq!(
            timeout_override(OnTimeout::AutoSkip, true),
            Some(OnTimeout::Escalate)
        );
        assert_eq!(timeout_override(OnTimeout::AutoSkip, false), None);
        assert_eq!(timeout_override(OnTimeout::Delegate, true), None);
        assert_eq!(timeout_override(OnTimeout::Escalate, true), None);
    }

    /// Every name is one its module really sends: a renamed fact would be shown to everybody.
    #[test]
    fn pay_facts_are_facts_of_their_type() {
        for code in MONEY_TYPES.iter().chain(OTHER_BUILTIN_TYPES) {
            let sent = crate::request_names::builtin_facts(code).unwrap();
            if let Some(pay) = pay_facts(code) {
                assert!(pay.keys.iter().all(|key| sent.contains(key)), "{code}");
            }
            // A new amount is listed, or it would be shown to everybody.
            for key in sent.iter().filter(|key| {
                key.ends_with("_total") || key.ends_with("amount") || **key == "principal"
            }) {
                assert!(pay_facts(code).unwrap().keys.contains(key), "{code} {key}");
            }
        }
    }

    #[test]
    fn only_the_amounts_are_taken_out() {
        let mut facts: Facts =
            serde_json::from_value(json!({"month": "2026-11", "net_total": 5})).unwrap();
        let pay = pay_facts("payroll_run").unwrap();
        assert!(pay.take_from(&mut facts));
        assert_eq!(json!(facts), json!({"month": "2026-11"}));
        assert!(!pay.take_from(&mut facts));
    }
}
