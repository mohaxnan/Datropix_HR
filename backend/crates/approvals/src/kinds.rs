//! One descriptor per built-in request kind (T-0234 slice 1): the ONE place that says what a kind of
//! request is, what it moves, what a condition may ask about it, which task event it fires, which
//! record it is about and which job applies its decision.
//!
//! Readers: [`crate::money`] (money types, pay facts), [`crate::request_names`] (condition facts,
//! owning module), the tasks crate (request events of the catalog, the record of a module's request)
//! and the worker (the decision subscriptions). They hold no list of their own.
//!
//! Why the list lives here and not in each module crate: the modules depend on this crate (and on
//! tasks), never the other way round (architecture/module-boundaries.md). The descriptor of a module's
//! kind is therefore written here, with the module named in it, and the worker test
//! `every_kind_is_the_one_its_module_wires` holds it against the module's own constants (type code,
//! module, decision job) and the registered handlers.
//!
//! What stays in the module: the names, the default chain and `ensure_builtin_type`
//! ([`crate::config::BuiltinType`]), the decision handler and its construction in the worker
//! (each needs its own ports).
//!
//! A new kind: one entry below, its `BuiltinType` in its module, and (new module only) its decision
//! handler registered in the worker.

use access::Permission;
use jobs::EventType;

use crate::money::PayFacts;
use crate::{REQUEST_APPROVED, REQUEST_CANCELLED, REQUEST_REJECTED, REQUEST_RETURNED};

/// A built-in request kind.
#[derive(Debug)]
pub struct RequestKindDescriptor {
    /// The request type code (`approval_request_types.code`).
    pub code: &'static str,
    /// The owning module as written in `approval_request_types.module` and in the approvals events.
    pub module: &'static str,
    /// Approving it moves money (T-0160): a person confirms, never the clock. A money kind makes its
    /// whole module a money module ([`crate::money::is_money_type`]).
    pub money: bool,
    /// A person approves it, never the system or the clock, although it is not money: the same rules as a
    /// money kind ([`crate::money::needs_person`]), for this kind only and not for its whole module. For a
    /// kind whose approval opens a gate (the monthly sheet as the pay gate, T-0244 S6).
    pub needs_person: bool,
    /// A person rejects it too: no AUTO_REJECT step (s938-2). Only with `needs_person`.
    pub person_rejects: bool,
    /// The person it is about is a party: he opens it and is told how it ended. `false` (T-0299): he learns nothing of it
    /// here, whatever his rights, because the module tells him itself once it is his case. He never decides it either way.
    pub subject_told: bool,
    /// Who opens a request of it without being a party or a step of its path: the company-wide right of the
    /// owning module, besides `approvals.request.read` (s876-1). `None` = `approvals.request.read` alone.
    pub reader_right: Option<Permission>,
    /// The right that shows its amounts, and which facts are amounts (T-0206).
    pub pay_facts: Option<PayFacts>,
    /// (exact share of the wage, its band): the band is what a reader without the payroll right sees
    /// (T-0233b).
    pub share_fact: Option<(&'static str, &'static str)>,
    /// Every fact its module sends with the request: what a condition may ask about (T-0199 W3).
    pub condition_facts: &'static [&'static str],
    /// The task record its request is about (`TaskRecordType` code of the tasks crate); `None` = none.
    pub record_type: Option<&'static str>,
    /// The catalog event of the tasks crate that an approved request of it fires, besides
    /// REQUEST_APPROVED.
    pub task_event: Option<TaskEvent>,
    /// The job of its module that applies the decision.
    pub decision: DecisionJob,
}

/// A catalog event of the tasks crate (spec 11 §8) fired by an approved request. Its record is the
/// kind's `record_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskEvent {
    pub code: &'static str,
    /// `TaskSource` code of the tasks crate.
    pub source: &'static str,
    /// The record state that proves the task done (Rule P); `None` = checklist / assignee's word.
    pub proof_state: Option<&'static str>,
    pub default_due_days: i32,
    /// A module publishes the proof today.
    pub available: bool,
    pub title_key: &'static str,
}

/// The job that applies decisions, and which decisions it hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecisionJob {
    /// The `JobKind` of the module (`<module>::decision::DECISION_JOB`).
    pub job: &'static str,
    /// It also hears a request returned for changes (T-0185): only a module that reopens its record.
    pub on_returned: bool,
}

impl DecisionJob {
    /// The approvals events this job is subscribed to.
    pub fn events(&self) -> Vec<EventType> {
        let mut events = vec![REQUEST_APPROVED, REQUEST_REJECTED, REQUEST_CANCELLED];
        if self.on_returned {
            events.push(REQUEST_RETURNED);
        }
        events
    }
}

const fn decided(job: &'static str) -> DecisionJob {
    DecisionJob {
        job,
        on_returned: false,
    }
}

/// The attendance job: it also hears a returned request, because a returned sheet review opens the sheet again
/// (T-0244 S6). A returned request of its other kinds changes nothing there.
const TIME_DECISION: DecisionJob = DecisionJob {
    job: "time.correction.decided",
    on_returned: true,
};

const fn pay(
    permission: &'static str,
    company_wide: bool,
    keys: &'static [&'static str],
) -> Option<PayFacts> {
    Some(PayFacts {
        permission: Permission::new(permission),
        company_wide,
        keys,
    })
}

/// Every built-in request kind. The order is the order of the worker's subscriptions and of the
/// request events in the tasks catalog.
pub const REQUEST_KINDS: &[RequestKindDescriptor] = &[
    RequestKindDescriptor {
        code: "leave",
        module: "leave",
        money: false,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &["leave_type_code", "days"],
        record_type: Some("LEAVE_REQUEST"),
        task_event: Some(TaskEvent {
            code: "LEAVE_APPROVED",
            source: "LEAVE",
            proof_state: None,
            default_due_days: 1,
            available: true,
            title_key: "tasks.auto.leave_follow_up",
        }),
        decision: decided("leave.request.decided"),
    },
    RequestKindDescriptor {
        code: "attendance_correction",
        module: "time",
        money: false,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &["work_date"],
        record_type: None,
        task_event: None,
        decision: TIME_DECISION,
    },
    RequestKindDescriptor {
        code: "short_absence",
        module: "time",
        money: false,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &[
            "work_date",
            "from_time",
            "to_time",
            "minutes",
            "month_minutes",
            "limit_minutes",
        ],
        record_type: None,
        task_event: None,
        decision: TIME_DECISION,
    },
    // Overtime asked for (T-0207): HR accepts the minutes on the sheet, approval pays nothing.
    RequestKindDescriptor {
        // Approved overtime is paid, so it is treated as money, but by its code only: the other kinds of its module are not
        // (q1155-1). It names no amount.
        code: "overtime_request",
        module: "time",
        money: false,
        needs_person: true,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: pay("payroll.run.read", true, &[]),
        share_fact: None,
        condition_facts: &["work_date", "minutes", "worked_minutes"],
        record_type: None,
        task_event: None,
        decision: TIME_DECISION,
    },
    // A new phone for self check-in (T-0242 slice 3): approved, it becomes the employee's bound phone. Never the key.
    RequestKindDescriptor {
        code: "time.device_binding",
        module: "time",
        money: false,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &["platform", "label"],
        record_type: None,
        task_event: None,
        decision: TIME_DECISION,
    },
    // The monthly sheet sent for review (T-0244 S6): approved, pay reads it as confirmed; returned, rejected or
    // cancelled, it is open again. Nothing in it is an amount, but its approval is the pay gate: a person
    // approves it (s879-1). Not `money`: that would make every kind of `time` a money kind.
    RequestKindDescriptor {
        code: "attendance_review",
        module: "time",
        money: false,
        needs_person: true,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &[
            "month",
            "legal_entity_name_ar",
            "legal_entity_name_en",
            "employee_count",
            "pay_group_name_ar",
            "pay_group_name_en",
            "left_out",
            "days_with_punches",
        ],
        record_type: None,
        task_event: None,
        decision: TIME_DECISION,
    },
    RequestKindDescriptor {
        code: "payroll_run",
        module: "payroll",
        money: true,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: pay(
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
        share_fact: None,
        condition_facts: &[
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
        record_type: Some("PAYROLL_RUN"),
        task_event: None,
        decision: DecisionJob {
            job: "payroll.run.decided",
            on_returned: true,
        },
    },
    // A business trip (T-0270): approved, it is paid by his trip policy. No amount is in the request, so none is named in its pay facts: the
    // trip says it to who may see it. It is about no task record: a trip is no payroll run.
    RequestKindDescriptor {
        code: "business_trip",
        module: "payroll",
        money: true,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: pay("payroll.run.read", true, &[]),
        share_fact: None,
        condition_facts: &["city", "first_day", "last_day", "days", "allowances"],
        record_type: None,
        task_event: None,
        decision: DecisionJob {
            job: "payroll.run.decided",
            on_returned: true,
        },
    },
    // Flight tickets (T-0297): as a business trip, paid by the ticket policy.
    RequestKindDescriptor {
        code: "flight_ticket",
        module: "payroll",
        money: true,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: pay("payroll.run.read", true, &[]),
        share_fact: None,
        condition_facts: &[
            "ticket_year",
            "ticket_count",
            "family_members",
            "hire_date",
            "ticket_paid_this_year",
        ],
        record_type: None,
        task_event: None,
        decision: DecisionJob {
            job: "payroll.run.decided",
            on_returned: true,
        },
    },
    // Employee loan / advance.
    RequestKindDescriptor {
        code: "loan",
        module: "loans",
        money: true,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: pay(
            "loans.loan.read",
            false,
            &[
                "principal",
                "monthly_amount",
                "installment_share_bp",
                "installment_share_band",
            ],
        ),
        share_fact: Some(("installment_share_bp", "installment_share_band")),
        condition_facts: &[
            "kind",
            "principal",
            "installment_count",
            "monthly_amount",
            "first_month",
            "installment_share_bp",
            "installment_share_band",
            "warnings",
        ],
        record_type: Some("LOAN"),
        task_event: Some(LOAN_APPROVED),
        decision: decided("loans.loan.decided"),
    },
    // Employee change to a loan: postpone / reschedule / early settlement (T-0154). The tasks crate
    // matches by module, so an approved change fires LOAN_APPROVED and links the loan, as before.
    RequestKindDescriptor {
        code: "loan_change",
        module: "loans",
        money: true,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: pay(
            "loans.loan.read",
            false,
            &["postponed_amount", "monthly_amount", "settle_amount"],
        ),
        share_fact: None,
        condition_facts: &[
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
        record_type: Some("LOAN"),
        task_event: Some(LOAN_APPROVED),
        decision: decided("loans.loan.decided"),
    },
    // End-of-service and final settlement confirmation.
    RequestKindDescriptor {
        code: "eos_settlement",
        module: "eos",
        money: true,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: pay(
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
        share_fact: None,
        condition_facts: &[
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
        record_type: Some("EOS_SETTLEMENT"),
        task_event: None,
        decision: decided("eos.settlement.decided"),
    },
    // An employee's request for a custody item (T-0154).
    RequestKindDescriptor {
        code: "custody_request",
        module: "custody",
        money: false,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &["kind", "category"],
        record_type: None,
        task_event: None,
        decision: decided("custody.request.decide"),
    },
    RequestKindDescriptor {
        code: "letter",
        module: "letters",
        money: false,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &["letter_type", "language"],
        record_type: Some("LETTER"),
        task_event: Some(TaskEvent {
            code: "LETTER_APPROVED",
            source: "LETTER",
            proof_state: Some("ISSUED"),
            default_due_days: 2,
            available: false,
            title_key: "tasks.auto.letter_issue",
        }),
        decision: decided("letters.letter.decided"),
    },
    RequestKindDescriptor {
        // The employee is heard and a person decides, never the system (q1157-3).
        code: "discipline_penalty",
        module: "discipline",
        money: false,
        needs_person: true,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: pay("discipline.violation.read", false, &["deduction_amount"]),
        share_fact: None,
        condition_facts: &[
            "violation_code",
            "occurrence",
            "penalty_kind",
            "deduction_amount",
        ],
        record_type: Some("VIOLATION"),
        task_event: None,
        decision: decided("discipline.violation.decided"),
    },
    // What a manager reported about somebody (T-0299): approved, it becomes a violation whose penalty is approved by its own
    // request. The person it is about hears of it only then. What was written is NOT a fact.
    RequestKindDescriptor {
        code: "violation_report",
        module: "discipline",
        money: false,
        needs_person: true,
        person_rejects: false,
        subject_told: false,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &["violation_code", "severity"],
        record_type: None,
        task_event: None,
        decision: decided("discipline.violation.decided"),
    },
    // The employee's own resignation (T-0257 slice 1): approved, it opens an exit case. Its module is
    // `exit`, not `eos`: a resignation moves no money, the settlement that follows is its own kind.
    // The company switches it on itself (`config::ensure_optional_builtin_type`). The reason he gives
    // is NOT a fact: a path chosen by it would tell the reason to people who may not read it.
    // A person always decides it, both ways, never the system or the clock (s876-4, s938-2).
    RequestKindDescriptor {
        code: "resignation",
        module: "exit",
        money: false,
        needs_person: true,
        person_rejects: true,
        subject_told: true,
        reader_right: Some(Permission::new("eos.exit.read")),
        pay_facts: None,
        share_fact: None,
        condition_facts: &[
            "last_working_day",
            "notice_required_days",
            "notice_given_days",
            "notice_shortfall_days",
        ],
        record_type: None,
        task_event: None,
        decision: decided("eos.resignation.decided"),
    },
    // A change of an approved leave (T-0153): cancel, early return, extend, confirm the return. Its own module, so that its
    // decisions reach its own job and no task rule of an approved leave fires for it.
    RequestKindDescriptor {
        code: "leave_change",
        module: "leave_change",
        money: false,
        needs_person: false,
        person_rejects: false,
        subject_told: true,
        reader_right: None,
        pay_facts: None,
        share_fact: None,
        condition_facts: &[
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
        record_type: None,
        task_event: None,
        decision: decided("leave.change.decided"),
    },
];

const LOAN_APPROVED: TaskEvent = TaskEvent {
    code: "LOAN_APPROVED",
    source: "LOAN",
    proof_state: Some("DISBURSED"),
    default_due_days: 3,
    available: false,
    title_key: "tasks.auto.loan_disburse",
};

/// The descriptor of the built-in kind `code`.
pub fn kind(code: &str) -> Option<&'static RequestKindDescriptor> {
    REQUEST_KINDS.iter().find(|kind| kind.code == code)
}

/// Built-in kinds NOBODY may switch on yet: the server refuses to enable them on every path (s938-1).
/// `resignation` waits for the rest of T-0257 S1b, its screens and the legal answer of T-0276. To lift the
/// hold, take the code out of this list; nothing else changes.
pub const NOT_READY_KINDS: &[&str] = &["resignation"];

/// The field error code (on `enabled`) of a kind of [`NOT_READY_KINDS`].
pub const KIND_NOT_READY: &str = "KIND_NOT_READY";

/// 409 `enabled` [`KIND_NOT_READY`] when the built-in kind `code` would be switched on although it is held.
/// A company's own type that holds the code is not the kind.
pub(crate) fn check_ready(
    code: &str,
    module: Option<&str>,
    enabled: bool,
) -> Result<(), kernel::AppError> {
    if !enabled || !NOT_READY_KINDS.contains(&code) || is_taken_builtin_code(code, module) {
        return Ok(());
    }
    let mut refused = crate::conflict("This kind of request cannot be switched on yet.");
    refused.details = vec![crate::field_error("enabled", KIND_NOT_READY)];
    Err(refused)
}

/// Does a type of `module` take the code of a built-in kind that is not its own (s876-3)? The decision
/// job of the kind never hears such a type: its requests would wait for good.
pub fn is_taken_builtin_code(code: &str, module: Option<&str>) -> bool {
    kind(code).is_some_and(|kind| module != Some(kind.module))
}

/// Every built-in type code, in list order.
pub fn codes() -> impl Iterator<Item = &'static &'static str> {
    REQUEST_KINDS.iter().map(|kind| &kind.code)
}

/// The kinds of `module`.
pub fn of_module(module: &str) -> impl Iterator<Item = &'static RequestKindDescriptor> {
    REQUEST_KINDS
        .iter()
        .filter(move |kind| kind.module == module)
}

/// The decision jobs with their events, each job once, in list order (the worker subscribes them).
pub fn decision_jobs() -> Vec<DecisionJob> {
    let mut found: Vec<DecisionJob> = Vec::new();
    for kind in REQUEST_KINDS {
        if !found.iter().any(|known| known.job == kind.decision.job) {
            found.push(kind.decision);
        }
    }
    found
}

/// May the person a request of `code` is about know of it (`subject_told`)? Always of a type the company made.
pub fn subject_told(code: &str) -> bool {
    kind(code).is_none_or(|kind| kind.subject_told)
}

/// The kinds the person they are about must not learn of from the approvals (`subject_told`).
pub(crate) fn untold_codes() -> Vec<&'static str> {
    REQUEST_KINDS
        .iter()
        .filter(|kind| !kind.subject_told)
        .map(|kind| kind.code)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every descriptor is consistent in itself (T-0234).
    #[test]
    fn every_descriptor_is_consistent() {
        let mut codes: Vec<&str> = codes().copied().collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), REQUEST_KINDS.len(), "a code is listed twice");
        for kind in REQUEST_KINDS {
            let code = kind.code;
            // A money kind says which facts are its amounts and who may see them.
            assert!(
                !kind.money || kind.pay_facts.is_some(),
                "{code}: money without pay facts"
            );
            if let Some(pay) = &kind.pay_facts {
                assert!(
                    pay.keys
                        .iter()
                        .all(|key| kind.condition_facts.contains(key)),
                    "{code}"
                );
            }
            if let Some((exact, band)) = kind.share_fact {
                assert!(kind.condition_facts.contains(&exact), "{code}");
                assert!(kind.condition_facts.contains(&band), "{code}");
            }
            // A task event links the record of the kind; Rule P needs one.
            if let Some(event) = kind.task_event {
                assert!(
                    kind.record_type.is_some(),
                    "{code}: task event without a record"
                );
                assert!(
                    event
                        .code
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c == '_')
                );
                assert!(event.title_key.starts_with("tasks.auto."));
            }
            assert!(jobs::is_valid_name(kind.decision.job), "{code}");
            // The kinds of one module agree on what the module means to money, tasks and the worker
            // (the readers match by module).
            for other in of_module(kind.module) {
                assert_eq!(other.money, kind.money, "{code} / {}", other.code);
                // Two records of one module differ only where one kind has none: the tasks crate reads it by the kind.
                assert!(
                    other.record_type == kind.record_type
                        || other.record_type.is_none()
                        || kind.record_type.is_none(),
                    "{code} / {}",
                    other.code
                );
                assert_eq!(other.task_event, kind.task_event, "{code} / {}", other.code);
                assert_eq!(other.decision, kind.decision, "{code} / {}", other.code);
            }
        }
        // A task event belongs to one module (the tasks crate matches an event to its module).
        for kind in REQUEST_KINDS {
            if let Some(event) = kind.task_event {
                let one_module = REQUEST_KINDS
                    .iter()
                    .filter(|other| other.task_event.is_some_and(|e| e.code == event.code))
                    .all(|other| other.module == kind.module);
                assert!(one_module, "{}", event.code);
            }
        }
        // One job per module, never shared by two modules.
        for job in decision_jobs() {
            let mut modules: Vec<&str> = REQUEST_KINDS
                .iter()
                .filter(|kind| kind.decision.job == job.job)
                .map(|kind| kind.module)
                .collect();
            modules.sort_unstable();
            modules.dedup();
            assert_eq!(modules.len(), 1, "{}", job.job);
        }
    }

    /// s876-3: only the owning module of a built-in kind uses its code; any other code is free.
    #[test]
    fn a_builtin_code_belongs_to_its_module() {
        for kind in REQUEST_KINDS {
            assert!(!is_taken_builtin_code(kind.code, Some(kind.module)));
            for module in [None, Some("company_x")] {
                assert!(is_taken_builtin_code(kind.code, module), "{}", kind.code);
            }
        }
        assert!(!is_taken_builtin_code("resignation.other", None));
        assert!(!is_taken_builtin_code("company_x", Some("exit")));
    }

    /// s938-1: a held kind is refused only when it would be switched on, and only as the kind itself.
    #[test]
    fn a_held_kind_cannot_be_switched_on() {
        for code in NOT_READY_KINDS {
            let module = kind(code).map(|kind| kind.module);
            let refused = check_ready(code, module, true).unwrap_err();
            assert_eq!(refused.code, kernel::ErrorCode::Conflict);
            assert_eq!(refused.details[0].field, "enabled");
            assert_eq!(refused.details[0].code, KIND_NOT_READY);
            assert!(check_ready(code, module, false).is_ok());
            assert!(check_ready(code, None, true).is_ok());
        }
        assert!(check_ready("leave", Some("leave"), true).is_ok());
    }

    #[test]
    fn decision_jobs_hear_the_decisions_once_each() {
        let decisions = decision_jobs();
        assert_eq!(decisions.len(), 10);
        let returned: Vec<&str> = decisions
            .iter()
            .filter(|decision| decision.on_returned)
            .map(|decision| decision.job)
            .collect();
        assert_eq!(returned, ["time.correction.decided", "payroll.run.decided"]);
        assert_eq!(decisions[0].events().len(), 3);
        // Attendance opens a returned sheet review again.
        assert_eq!(decisions[1].job, "time.correction.decided");
        assert_eq!(decisions[1].events().len(), 4);
        // Payroll reopens a returned run.
        assert_eq!(decisions[2].job, "payroll.run.decided");
        assert_eq!(decisions[2].events().len(), 4);
    }
}
