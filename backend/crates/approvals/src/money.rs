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

use kernel::{AppError, FieldError};

use crate::chain::{IfNoActor, OnTimeout, StepSpec};
use crate::field_error;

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
}
