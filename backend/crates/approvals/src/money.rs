//! Money request types (card T-0160, Owner rule): payroll, loans and end of service / final
//! settlement are confirmed by a person, never by the clock. Which built-in kinds move money is said by
//! their descriptor ([`crate::kinds::REQUEST_KINDS`], `money`, T-0234); this module holds the rules.
//!
//! On such a type:
//! - no step may be decided by silence: neither AUTO_SKIP nor AUTO_APPROVE after its time limit
//!   ([`clock_problems`], also for a type that names an amount without moving money, and for a form that
//!   asks for one: [`never_by_clock`]);
//! - no step may have AUTO_APPROVE as its actor (T-0236), and the last step may not say `if_no_actor`
//!   SKIP; an AUTO_APPROVE actor stored around the rule waits for HR admin instead
//!   (`engine::first_active`, reason `auto_held`).
//!
//! On every type the last step that a PERSON decides is never passed by silence either (T-0236, q1157-1), also when
//! automatic steps follow it: that would approve the request without anybody. An AUTO_APPROVE step itself is the company's
//! own choice and stays allowed where no person must approve, also for a form with an amount (q1157-3).
//!
//! All of it is refused when a chain is saved, created with the type, or published; at run time a stored
//! path that still says so is treated as ESCALATE: the request stays pending with a person and an audit
//! row records it ([`crate::timeout`]). Handing the step to a named person (REASSIGN) decides nothing and is
//! allowed everywhere.
//!
//! The same rules hold for a kind that is not money but whose descriptor says `needs_person` (s879-1: the
//! review of the monthly attendance sheet, the pay gate; s876-4: a resignation; q1155-1, q1157-3: overtime, a penalty): [`needs_person`]. The field error code stays
//! NOT_ALLOWED_FOR_MONEY for them, the one code the clients know for "the system may not approve here".
//!
//! Every built-in type must have a descriptor: [`crate::config::ensure_builtin_type`] refuses one
//! without, so a new module cannot forget to decide.

use access::Permission;
use kernel::{AppError, FieldError};

use crate::chain::{IfNoActor, OnTimeout, StepActor, StepSpec};
use crate::condition::Facts;
use crate::field_error;

/// The right that shows what a person is paid, owes or loses, and which facts of a built-in type
/// say it (T-0206).
#[derive(Debug)]
pub struct PayFacts {
    pub permission: Permission,
    /// The module asks for a company-wide right (it has no reach inside the company).
    pub company_wide: bool,
    pub(crate) keys: &'static [&'static str],
}

impl PayFacts {
    /// Takes the amounts out of `facts`; true when there was one.
    pub fn take_from(&self, facts: &mut Facts) -> bool {
        let before = facts.len();
        facts.retain(|key, _| !self.keys.contains(&key.as_str()));
        facts.len() < before
    }
}

/// A share of the employee's wage as a reader without the payroll right sees it (T-0233b, Owner 2026-12-19): a
/// band, never the basis points. With the instalment the exact share gives the wage back almost exactly; a band
/// gives it only within a factor of at least 1.6 (and the outer bands only one bound):
/// - `WITHIN_LIMIT`: up to the company's limit (at most 10 %, Art. 92(1)): wage ≥ instalment / limit;
/// - `ABOVE_LIMIT`: above the limit, up to 20 %: wage between 5× and 10× the instalment (10 % limit);
/// - `UP_TO_A_THIRD`: above 20 %, up to a third: wage between 3× and 5×;
/// - `ABOVE_A_THIRD`: more than a third (Art. 93 caps all deductions at a half): wage < 3×.
///
/// The edges are fixed shares, not amounts, so two wages in one band look the same to him. Conditions in the
/// request designer still compare the exact share on the server (`installment_share_bp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ShareBand {
    WithinLimit,
    AboveLimit,
    UpToAThird,
    AboveAThird,
}

/// Basis points of the upper edges of [`ShareBand::AboveLimit`] and [`ShareBand::UpToAThird`] (a third rounded up,
/// as `share_bp` rounds).
const TWENTY_PERCENT_BP: i64 = 2_000;
const A_THIRD_BP: i64 = 3_334;

impl ShareBand {
    /// The band of `share_bp` against the company's limit `limit_bp`.
    pub const fn of(share_bp: i64, limit_bp: i64) -> Self {
        if share_bp <= limit_bp {
            ShareBand::WithinLimit
        } else if share_bp <= TWENTY_PERCENT_BP {
            ShareBand::AboveLimit
        } else if share_bp <= A_THIRD_BP {
            ShareBand::UpToAThird
        } else {
            ShareBand::AboveAThird
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            ShareBand::WithinLimit => "WITHIN_LIMIT",
            ShareBand::AboveLimit => "ABOVE_LIMIT",
            ShareBand::UpToAThird => "UP_TO_A_THIRD",
            ShareBand::AboveAThird => "ABOVE_A_THIRD",
        }
    }
}

/// The right that shows the exact share of a wage; anyone else sees a [`ShareBand`]. Declared by payroll.
pub const PAYROLL_READ: Permission = Permission::new("payroll.run.read");

/// The fact of a built-in type that holds an exact share of the wage, and the fact with its band, sent by
/// the module with it. `None` for a type without one.
pub fn share_fact(code: &str) -> Option<(&'static str, &'static str)> {
    crate::kinds::kind(code)?.share_fact
}

/// The pay facts of a built-in type; `None` when it has none. The codes are those of the owning modules: this crate is below them and cannot name their
/// constants. `the_rights_of_pay_facts_exist` (bins/api) holds them against the registry.
pub fn pay_facts(code: &str) -> Option<&'static PayFacts> {
    crate::kinds::kind(code)?.pay_facts.as_ref()
}

/// The field error code of a step choice a money type may not use.
pub const NOT_ALLOWED_FOR_MONEY: &str = "NOT_ALLOWED_FOR_MONEY";

/// The field error code of a last step of a person that silence would pass.
pub const NOT_ON_LAST_STEP: &str = "NOT_ON_LAST_STEP";

/// Does approving a request of this type move money? By code or by owning module (strict: either): a
/// type that names the module of a money kind is a money type too.
pub fn is_money_type(code: &str, module: Option<&str>) -> bool {
    crate::kinds::REQUEST_KINDS
        .iter()
        .any(|kind| kind.money && (kind.code == code || module == Some(kind.module)))
}

/// Must a person approve a request of this type? Every money type ([`is_money_type`]), and a built-in kind
/// whose descriptor says so (`needs_person`, by its code only: its module stays free). The rules of this
/// module about steps and timeouts apply to all of them.
pub fn needs_person(code: &str, module: Option<&str>) -> bool {
    is_money_type(code, module) || crate::kinds::kind(code).is_some_and(|kind| kind.needs_person)
}

/// Does a request of this type move money or name an amount?
pub fn carries_money(code: &str, module: Option<&str>) -> bool {
    is_money_type(code, module) || pay_facts(code).is_some()
}

/// May no step of this type be decided by silence? A form that asks for an amount adds itself to these.
pub fn never_by_clock(code: &str, module: Option<&str>) -> bool {
    carries_money(code, module) || needs_person(code, module)
}

/// Must a person also reject a request of this kind (s938-2)? Then an AUTO_REJECT step is refused when a
/// path is saved, and one stored before waits for a person.
pub fn person_rejects(code: &str) -> bool {
    crate::kinds::kind(code).is_some_and(|kind| kind.person_rejects)
}

/// Is `code` a built-in type, so classified money or not (it has a descriptor)?
pub fn is_classified_builtin(code: &str) -> bool {
    crate::kinds::kind(code).is_some()
}

/// Does no person decide after step `index` (0-based)? Then silence on it would end the request.
pub fn no_person_after(steps: &[StepSpec], index: usize) -> bool {
    steps
        .iter()
        .skip(index + 1)
        .all(|step| step.actor.is_automatic())
}

/// The time limits by which silence would decide, as `steps[i].on_timeout`: on any step when `never`
/// (NOT_ALLOWED_FOR_MONEY), else on the last one of a person (NOT_ON_LAST_STEP). An automatic step never waits.
pub fn clock_problems(steps: &[StepSpec], never: bool) -> Vec<FieldError> {
    steps
        .iter()
        .enumerate()
        .filter(|(_, step)| !step.actor.is_automatic())
        .filter(|(i, step)| {
            timeout_override(step.on_timeout, no_person_after(steps, *i), never).is_some()
        })
        .map(|(i, _)| {
            let code = if never {
                NOT_ALLOWED_FOR_MONEY
            } else {
                NOT_ON_LAST_STEP
            };
            field_error(format!("steps[{i}].on_timeout"), code)
        })
        .collect()
}

/// The other step choices a money type may not use, as `steps[i].<field>` / NOT_ALLOWED_FOR_MONEY.
fn step_problems(steps: &[StepSpec]) -> Vec<FieldError> {
    let mut problems = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let last = i + 1 == steps.len();
        // T-0236: the system never approves a step of money either (rejecting stays allowed).
        if step.actor == StepActor::AutoApprove {
            problems.push(refused(i, "actor"));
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

/// What a path of this type may not say: [`clock_problems`] on every type, `step_problems` when a person
/// must approve it, and an AUTO_REJECT step when a person must reject it too. `asks_amount` = the form of
/// the type has an amount field.
pub fn problems_of(
    code: &str,
    module: Option<&str>,
    asks_amount: bool,
    steps: &[StepSpec],
) -> Vec<FieldError> {
    let mut problems = clock_problems(steps, asks_amount || never_by_clock(code, module));
    if !needs_person(code, module) {
        return problems;
    }
    problems.extend(step_problems(steps));
    if person_rejects(code) {
        let rejecting = steps.iter().enumerate();
        problems.extend(
            rejecting
                .filter(|(_, step)| step.actor == StepActor::AutoReject)
                .map(|(i, _)| refused(i, "actor")),
        );
    }
    problems
}

/// [`problems_of`] of a built-in type, as a 400.
pub fn check_steps(code: &str, module: Option<&str>, steps: &[StepSpec]) -> Result<(), AppError> {
    let problems = problems_of(code, module, false, steps);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// What the timeout job does instead of passing a step by silence: on the last step of a person, and on any step when
/// `never` ([`never_by_clock`], or the form asks for an amount), ESCALATE. `None` = keep the step's choice.
pub fn timeout_override(on_timeout: OnTimeout, last: bool, never: bool) -> Option<OnTimeout> {
    match on_timeout {
        OnTimeout::AutoApprove | OnTimeout::AutoSkip if last || never => Some(OnTimeout::Escalate),
        // A hand-over to a person approves nothing.
        OnTimeout::AutoApprove
        | OnTimeout::AutoSkip
        | OnTimeout::Escalate
        | OnTimeout::Delegate
        | OnTimeout::Reassign => None,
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
            reassign_to_membership_id: None,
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
        for code in OLD_OTHER_BUILTIN_TYPES {
            assert!(!is_money_type(code, None), "{code}");
        }
        assert!(!is_money_type("req_0001", None));
    }

    // The hand lists before T-0234 slice 1. Kept until they are gone everywhere: the descriptors must
    // give the same answers.
    const OLD_MONEY_TYPES: &[&str] = &[
        "payroll_run",
        "business_trip",
        "flight_ticket",
        "loan",
        "loan_change",
        "eos_settlement",
    ];
    const OLD_MONEY_MODULES: &[&str] = &["payroll", "loans", "eos"];
    const OLD_OTHER_BUILTIN_TYPES: &[&str] = &[
        "leave",
        "leave_change",
        "attendance_correction",
        "short_absence",
        "overtime_request",
        "time.device_binding",
        "attendance_review",
        "letter",
        "discipline_penalty",
        "violation_report",
        "custody_request",
        "resignation",
    ];
    /// (code, permission, company-wide, amount facts) of the old `pay_facts`.
    const OLD_PAY_FACTS: &[(&str, &str, bool, &[&str])] = &[
        (
            "payroll_run",
            "payroll.run.read",
            true,
            &[
                "gross_total",
                "deduction_total",
                "net_total",
                "paid_net_total",
                "earlier_salary_total",
                "above_half_total",
                "outside_run_total",
                "outside_run_excess",
            ],
        ),
        ("business_trip", "payroll.run.read", true, &[]),
        ("flight_ticket", "payroll.run.read", true, &[]),
        (
            "eos_settlement",
            "eos.settlement.read",
            true,
            &[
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
                "attendance_left_out_to_pay",
                "attendance_left_out_to_take",
                "salary_to_pay",
                "salary_to_take",
                "award_by_formula",
                "award_raised_to_rules",
                "leave_by_formula",
                "leave_raised_to_rules",
                "compensation_by_formula",
                "compensation_raised_to_rules",
                "earlier_months_paid_less",
            ],
        ),
        (
            "loan",
            "loans.loan.read",
            false,
            &[
                "principal",
                "monthly_amount",
                "installment_share_bp",
                "installment_share_band",
            ],
        ),
        (
            "loan_change",
            "loans.loan.read",
            false,
            &["postponed_amount", "monthly_amount", "settle_amount"],
        ),
        // q1155-1: after the old list.
        ("overtime_request", "payroll.run.read", true, &[]),
        (
            "discipline_penalty",
            "discipline.violation.read",
            false,
            &["deduction_amount"],
        ),
    ];

    #[test]
    fn the_descriptors_answer_as_the_old_lists() {
        let mut old: Vec<&str> = OLD_MONEY_TYPES
            .iter()
            .chain(OLD_OTHER_BUILTIN_TYPES)
            .copied()
            .collect();
        let mut new: Vec<&str> = crate::kinds::codes().copied().collect();
        old.sort_unstable();
        new.sort_unstable();
        assert_eq!(new, old);
        let modules = [
            "payroll",
            "loans",
            "eos",
            "leave",
            "leave_change",
            "time",
            "letters",
            "discipline",
            "custody",
            "exit",
        ];
        for code in old.iter().chain(&["company_x", "req_0001"]) {
            assert_eq!(is_classified_builtin(code), old.contains(code), "{code}");
            for module in modules.iter().map(|module| Some(*module)).chain([None]) {
                let before = OLD_MONEY_TYPES.contains(code)
                    || module.is_some_and(|module| OLD_MONEY_MODULES.contains(&module));
                assert_eq!(is_money_type(code, module), before, "{code} {module:?}");
            }
            let before = OLD_PAY_FACTS.iter().find(|(old, ..)| old == code);
            match (pay_facts(code), before) {
                (None, None) => {}
                (Some(pay), Some((_, permission, company_wide, keys))) => {
                    assert_eq!(pay.permission.code(), *permission, "{code}");
                    assert_eq!(pay.company_wide, *company_wide, "{code}");
                    assert_eq!(pay.keys, *keys, "{code}");
                }
                (now, before) => panic!("{code}: {now:?} / {before:?}"),
            }
            let share =
                (*code == "loan").then_some(("installment_share_bp", "installment_share_band"));
            assert_eq!(share_fact(code), share, "{code}");
        }
    }

    /// s879-1: the sheet review is no money type, and its module is no money module, but a person approves it.
    #[test]
    fn a_kind_that_needs_a_person_follows_the_money_rules_without_being_money() {
        assert!(!is_money_type("attendance_review", Some("time")));
        assert!(needs_person("attendance_review", Some("time")));
        assert!(needs_person("attendance_review", None));
        // s876-4: a resignation too, and its module stays free.
        assert!(!is_money_type("resignation", Some("exit")));
        assert!(needs_person("resignation", Some("exit")));
        assert!(needs_person("resignation", None));
        assert!(!needs_person("company_x", Some("exit")));
        // q1155-1, q1157-3: overtime is paid, and a penalty is decided after the employee was heard.
        for (code, module) in [
            ("overtime_request", "time"),
            ("discipline_penalty", "discipline"),
        ] {
            assert!(!is_money_type(code, Some(module)), "{code}");
            assert!(
                needs_person(code, None) && carries_money(code, None),
                "{code}"
            );
        }
        // By its code only: the other kinds of its module, and a company type that names the module, stay free.
        for code in ["attendance_correction", "short_absence", "company_x"] {
            assert!(!needs_person(code, Some("time")), "{code}");
        }
        // Every money type needs a person, as before.
        for (code, module) in [("loan", None), ("company_x", Some("payroll"))] {
            assert!(needs_person(code, module), "{code}");
        }
        // Only automatic steps, or a clock that approves the last step: refused.
        let system = StepSpec {
            actor: StepActor::AutoApprove,
            membership_id: None,
            role_code: None,
            manager_level: None,
            sla_days: 0,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        };
        let error = check_steps("attendance_review", Some("time"), &[system]).unwrap_err();
        assert_eq!(error.details[0].field, "steps[0].actor");
        assert_eq!(error.details[0].code, NOT_ALLOWED_FOR_MONEY);
        for on_timeout in [OnTimeout::AutoApprove, OnTimeout::AutoSkip] {
            let last = [step(on_timeout, None)];
            let error = check_steps("attendance_review", Some("time"), &last).unwrap_err();
            assert_eq!(error.details[0].field, "steps[0].on_timeout");
        }
        // People in one or two steps: allowed.
        let people = [
            step(OnTimeout::Escalate, None),
            step(OnTimeout::Delegate, None),
        ];
        assert!(check_steps("attendance_review", Some("time"), &people[..1]).is_ok());
        assert!(check_steps("attendance_review", Some("time"), &people).is_ok());
    }

    #[test]
    fn silence_never_decides_money_nor_the_last_step() {
        // Nobody found for a step is not silence: it may still be passed over, except the last one.
        let handed = StepSpec {
            reassign_to_membership_id: Some(uuid::Uuid::now_v7()),
            ..step(OnTimeout::Reassign, None)
        };
        let ok = vec![
            step(OnTimeout::Escalate, Some(IfNoActor::Skip)),
            step(OnTimeout::Delegate, None),
            handed,
        ];
        assert!(check_steps("loan", None, &ok).is_ok());
        let silent = vec![
            step(OnTimeout::AutoSkip, None),
            step(OnTimeout::AutoApprove, None),
            step(OnTimeout::AutoSkip, Some(IfNoActor::Skip)),
        ];
        let found =
            |code: &str, module: Option<&str>, asks_amount: bool| -> Vec<(String, String)> {
                problems_of(code, module, asks_amount, &silent)
                    .into_iter()
                    .map(|problem| (problem.field, problem.code))
                    .collect()
            };
        let all = |names: &[&str]| -> Vec<(String, String)> {
            names
                .iter()
                .map(|name| ((*name).to_owned(), NOT_ALLOWED_FOR_MONEY.to_owned()))
                .collect()
        };
        let clock = [
            "steps[0].on_timeout",
            "steps[1].on_timeout",
            "steps[2].on_timeout",
        ];
        let mut money = clock.to_vec();
        money.push("steps[2].if_no_actor");
        assert_eq!(found("loan", None, false), all(&money));
        // It names an amount although it moves none, or its form asks for one.
        assert_eq!(found("overtime_request", None, false), all(&money));
        assert_eq!(found("discipline_penalty", None, false), all(&money));
        assert_eq!(found("req_0001", None, true), all(&clock));
        // Only automatic steps follow the second one: it is the last that a person decides (q1157-1).
        let system = |actor| StepSpec {
            actor,
            sla_days: 0,
            role_code: None,
            ..step(OnTimeout::Escalate, None)
        };
        let path = [
            step(OnTimeout::AutoSkip, None),
            step(OnTimeout::AutoSkip, None),
            system(StepActor::AutoApprove),
            system(StepActor::AutoApprove),
        ];
        let problems = clock_problems(&path, false);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].field, "steps[1].on_timeout");
        assert_eq!(problems[0].code, NOT_ON_LAST_STEP);
        // Every other type: only the last step.
        for (code, module) in [("leave", Some("leave")), ("req_0001", None)] {
            assert_eq!(
                found(code, module, false),
                [(
                    "steps[2].on_timeout".to_owned(),
                    NOT_ON_LAST_STEP.to_owned()
                )],
                "{code}"
            );
        }
    }

    #[test]
    fn money_paths_never_let_the_system_approve_a_step() {
        let system = |actor| StepSpec {
            actor,
            membership_id: None,
            role_code: None,
            manager_level: None,
            sla_days: 0,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        };
        let path = vec![
            system(StepActor::AutoApprove),
            step(OnTimeout::Escalate, None),
        ];
        let fields: Vec<String> = step_problems(&path).into_iter().map(|p| p.field).collect();
        assert_eq!(fields, ["steps[0].actor"]);
        for (code, module) in [
            ("payroll_run", None),
            ("loan", None),
            ("eos_settlement", None),
            ("company_x", Some("loans")),
        ] {
            let error = check_steps(code, module, &path).unwrap_err();
            assert_eq!(error.details[0].code, NOT_ALLOWED_FOR_MONEY, "{code}");
        }
        // Rejecting by the system moves no money: allowed on a money type.
        assert!(check_steps("loan", None, &[system(StepActor::AutoReject)]).is_ok());
        // s938-2: a resignation is rejected by a person too.
        let error = check_steps(
            "resignation",
            Some("exit"),
            &[system(StepActor::AutoReject)],
        );
        assert_eq!(error.unwrap_err().details[0].field, "steps[0].actor");
        // Not a money type: the system may approve.
        assert!(check_steps("leave", Some("leave"), &path).is_ok());
    }

    #[test]
    fn stored_paths_escalate_instead_of_approving() {
        for silence in [OnTimeout::AutoApprove, OnTimeout::AutoSkip] {
            for (last, never) in [(true, false), (false, true), (true, true)] {
                assert_eq!(
                    timeout_override(silence, last, never),
                    Some(OnTimeout::Escalate)
                );
            }
            assert_eq!(timeout_override(silence, false, false), None);
        }
        for person in [
            OnTimeout::Delegate,
            OnTimeout::Escalate,
            OnTimeout::Reassign,
        ] {
            assert_eq!(timeout_override(person, true, true), None);
        }
    }

    /// Every name is one its module really sends: a renamed fact would be shown to everybody.
    #[test]
    fn pay_facts_are_facts_of_their_type() {
        for code in crate::kinds::codes() {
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
    fn a_share_is_shown_as_its_band() {
        use ShareBand as B;
        // The company limit of the law (10 %) and a lower one (5 %).
        for (share, limit, band) in [
            (1_000, 1_000, B::WithinLimit),
            (1_001, 1_000, B::AboveLimit),
            (600, 500, B::AboveLimit),
            (2_000, 1_000, B::AboveLimit),
            (2_001, 1_000, B::UpToAThird),
            (3_334, 1_000, B::UpToAThird),
            (3_335, 1_000, B::AboveAThird),
        ] {
            assert_eq!(ShareBand::of(share, limit), band, "{share} of {limit}");
        }
        // Two wages, one instalment of 1,000.00: 5,000.00 (20 %) and 6,000.00 (16.67 %) look the same.
        assert_eq!(ShareBand::of(2_000, 1_000), ShareBand::of(1_667, 1_000));
        let (key, band) = share_fact("loan").unwrap();
        let sent = crate::request_names::builtin_facts("loan").unwrap();
        assert!(sent.contains(&key) && sent.contains(&band));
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
