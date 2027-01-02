//! Chain steps and chain selection (spec §3, §5; design delta D3).
//!
//! Selection rule: among the ACTIVE chains of a request type, the one with the highest priority
//! whose condition matches; a chain without a condition matches everything (the fallback). Active
//! priorities are unique per type (DB index), so there is never a tie.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::condition::{Condition, Facts};
use crate::field_error;
use crate::org::HeadOf;
use kernel::AppError;

pub const MAX_STEPS: usize = 20;
pub const MAX_SLA_DAYS: u16 = 90;
/// The line manager up to the fifth level: the direct manager, his manager, … (T-0236).
pub const MAX_MANAGER_LEVEL: u8 = 5;

/// The field error of a timeout or a missing-approver rule on a step the system decides.
pub const NOT_FOR_AUTOMATIC_STEP: &str = "NOT_FOR_AUTOMATIC_STEP";
/// The field error of a REASSIGN without its employee.
pub const REQUIRED: &str = "REQUIRED";
/// The field error of a REASSIGN step without a timeout (`sla_days` 0: it would never fire).
pub const REQUIRED_FOR_REASSIGN: &str = "REQUIRED_FOR_REASSIGN";
/// The field error of a named employee on a step whose timeout does not reassign (T-0236).
pub const ONLY_FOR_REASSIGN: &str = "ONLY_FOR_REASSIGN";

/// Who decides a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StepActor {
    /// One named member (`membership_id`).
    Person,
    /// Any member holding the role (`role_code`) whose scope covers the subject.
    Role,
    /// The subject's line manager at `manager_level` (1 = direct manager).
    DirectManager,
    /// The head of the subject's department, else of the nearest unit above with one (T-0171).
    DepartmentHead,
    /// The head of the subject's main department: the top unit of the tree his department is in
    /// (T-0236). Only that unit's head; nobody → the step's `if_no_actor`.
    MainDepartmentHead,
    /// The manager of the subject's branch: the head of his work location (T-0236). Nobody → the
    /// step's `if_no_actor`.
    BranchManager,
    /// The manager of the area of the subject's work location (T-0236 G7a). Nobody → the step's
    /// `if_no_actor`, as for the two kinds below.
    AreaManager,
    /// The manager of the subject's business unit.
    BusinessUnitManager,
    /// The main manager of an employee group the subject is a member of today; of several groups the
    /// oldest one whose manager can approve. Extra managers of a group never approve.
    GroupManager,
    /// Nobody: the system approves the step the moment it becomes active and the path goes on; after
    /// the last step the request is approved (T-0236). Never on a money type ([`crate::money`]), and
    /// never past a rule of the owning module ([`crate::DecideGuard`]): then the step goes to HR
    /// admin instead (reason `auto_held`).
    AutoApprove,
    /// Nobody: the system rejects the request the moment this step becomes active (T-0236), e.g. a
    /// path whose condition describes requests the company never grants.
    AutoReject,
}

impl StepActor {
    /// The system decides the step: no person, no timeout.
    pub const fn is_automatic(self) -> bool {
        matches!(self, StepActor::AutoApprove | StepActor::AutoReject)
    }

    /// The unit whose head answers the step: THE table of head kinds (T-0236). A new kind = a
    /// variant here, its row here and its lookup in the directory ([`crate::OrgDirectory::head`]).
    pub const fn head_of(self) -> Option<HeadOf> {
        match self {
            StepActor::DepartmentHead => Some(HeadOf::Department),
            StepActor::MainDepartmentHead => Some(HeadOf::MainDepartment),
            StepActor::BranchManager => Some(HeadOf::Branch),
            StepActor::AreaManager => Some(HeadOf::Area),
            StepActor::BusinessUnitManager => Some(HeadOf::BusinessUnit),
            StepActor::GroupManager => Some(HeadOf::Group),
            StepActor::Person
            | StepActor::Role
            | StepActor::DirectManager
            | StepActor::AutoApprove
            | StepActor::AutoReject => None,
        }
    }
}

/// What happens when a step stays undecided for `sla_days`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OnTimeout {
    /// Reassign up: the next manager, then HR_ADMIN, then OWNER.
    Escalate,
    /// Skip the step (system decision). Never on the last step and never on a path that carries money
    /// ([`crate::money::clock_problems`]): refused on save, and a stored one escalates.
    AutoSkip,
    /// Reassign to the assignee's active delegate; without one, escalate.
    Delegate,
    /// The same as [`OnTimeout::AutoSkip`], with the same limits: silence never approves a request
    /// (T-0236). Kept for paths stored before.
    AutoApprove,
    /// Hand the step to the named employee of the step (`reassign_to_membership_id`, T-0236). When he
    /// is a party of the request, has left or holds the step already: ESCALATE, and the history names
    /// him with the reason. Allowed on every step of every path. One choice per step, so never
    /// together with a skip.
    Reassign,
}

/// One step of a chain (stored as JSON in the chain and copied into each request at submit).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct StepSpec {
    pub actor: StepActor,
    /// PERSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub membership_id: Option<Uuid>,
    /// ROLE only, e.g. `hr_admin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_code: Option<String>,
    /// DIRECT_MANAGER only, 1–5 (1 = direct manager, 2 = his manager, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manager_level: Option<u8>,
    /// 0 = no timeout; calendar days, at most 90. Always 0 on AUTO_APPROVE / AUTO_REJECT.
    pub sla_days: u16,
    /// Not used on AUTO_APPROVE / AUTO_REJECT (they never wait).
    pub on_timeout: OnTimeout,
    /// When the step has no approver (missing manager, inactive person, empty role): ESCALATE to HR
    /// admin (default) or SKIP the step (T-0147 §3.4). The last step is never skipped: it escalates,
    /// so a request never ends without a decider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_no_actor: Option<IfNoActor>,
    /// `on_timeout` REASSIGN only: the active employee who takes the step after `sla_days`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reassign_to_membership_id: Option<Uuid>,
}

/// What happens when a step has no approver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IfNoActor {
    /// To HR admin (else OWNER), as before.
    Escalate,
    /// Skip the step (not the last one).
    Skip,
}

/// Structural checks of a chain's steps (references are checked against the database by the
/// configuration service). Field errors name `steps[i].<field>`.
pub fn validate_steps(steps: &[StepSpec]) -> Result<(), AppError> {
    let mut problems = Vec::new();
    if steps.is_empty() || steps.len() > MAX_STEPS {
        problems.push(field_error("steps", "INVALID_LENGTH"));
    }
    for (i, step) in steps.iter().enumerate() {
        let at = |field: &str| format!("steps[{i}].{field}");
        let (person, role, level) = (
            step.membership_id.is_some(),
            step.role_code.is_some(),
            step.manager_level.is_some(),
        );
        let shape_ok = match step.actor {
            StepActor::Person => person && !role && !level,
            StepActor::Role => role && !person && !level,
            StepActor::DirectManager => level && !person && !role,
            // A head kind or the system: the step names nobody.
            StepActor::DepartmentHead
            | StepActor::MainDepartmentHead
            | StepActor::BranchManager
            | StepActor::AreaManager
            | StepActor::BusinessUnitManager
            | StepActor::GroupManager
            | StepActor::AutoApprove
            | StepActor::AutoReject => !person && !role && !level,
        };
        if !shape_ok {
            problems.push(field_error(at("actor"), "FIELDS_DO_NOT_MATCH_ACTOR"));
        }
        if let Some(level) = step.manager_level
            && !(1..=MAX_MANAGER_LEVEL).contains(&level)
        {
            problems.push(field_error(at("manager_level"), "OUT_OF_RANGE"));
        }
        if let Some(code) = &step.role_code
            && !is_role_code(code)
        {
            problems.push(field_error(at("role_code"), "INVALID_VALUE"));
        }
        if step.sla_days > MAX_SLA_DAYS {
            problems.push(field_error(at("sla_days"), "OUT_OF_RANGE"));
        }
        // The system decides at once: nothing to wait for and nobody to miss.
        if step.actor.is_automatic() {
            if step.sla_days != 0 {
                problems.push(field_error(at("sla_days"), NOT_FOR_AUTOMATIC_STEP));
            }
            if step.if_no_actor.is_some() {
                problems.push(field_error(at("if_no_actor"), NOT_FOR_AUTOMATIC_STEP));
            }
            if step.on_timeout == OnTimeout::Reassign {
                problems.push(field_error(at("on_timeout"), NOT_FOR_AUTOMATIC_STEP));
            }
        }
        // REASSIGN names its employee and waits for some days; nobody is named for another choice
        // (a skip and a hand-over are never both on one step).
        match (step.on_timeout, step.reassign_to_membership_id) {
            (OnTimeout::Reassign, None) => {
                problems.push(field_error(at("reassign_to_membership_id"), REQUIRED));
            }
            (OnTimeout::Reassign, Some(_)) if step.sla_days == 0 && !step.actor.is_automatic() => {
                problems.push(field_error(at("sla_days"), REQUIRED_FOR_REASSIGN));
            }
            (OnTimeout::Reassign, Some(_)) | (_, None) => {}
            (_, Some(_)) => {
                problems.push(field_error(
                    at("reassign_to_membership_id"),
                    ONLY_FOR_REASSIGN,
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// `^[a-z][a-z0-9_.]{0,62}$` (roles.code).
pub fn is_role_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'.')
}

/// A chain as selection sees it.
#[derive(Debug, Clone)]
pub struct ChainCandidate {
    pub id: Uuid,
    pub priority: i32,
    pub active: bool,
    pub condition: Option<Condition>,
}

/// The highest-priority active chain whose condition matches (no condition = always matches).
pub fn select_chain<'a>(
    chains: &'a [ChainCandidate],
    request: &Facts,
    employee: &Facts,
) -> Option<&'a ChainCandidate> {
    chains
        .iter()
        .filter(|chain| chain.active)
        .filter(|chain| {
            chain
                .condition
                .as_ref()
                .is_none_or(|condition| condition.matches(request, employee))
        })
        .max_by_key(|chain| chain.priority)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn chain(priority: i32, active: bool, condition: Option<serde_json::Value>) -> ChainCandidate {
        ChainCandidate {
            id: Uuid::now_v7(),
            priority,
            active,
            condition: condition.map(|value| Condition::parse(&value).unwrap()),
        }
    }

    fn facts(value: serde_json::Value) -> Facts {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn selection_priority_conditions_inactive_and_fallback() {
        let big = json!({"field": "request.amount_halalas", "op": "gte", "value": 1_000_000});
        let mid = json!({"field": "request.amount_halalas", "op": "gte", "value": 100_000});
        let fallback = chain(0, true, None);
        let chains = vec![
            fallback.clone(),
            chain(10, true, Some(mid)),
            chain(20, true, Some(big.clone())),
            chain(99, false, Some(big)),
        ];
        let pick = |amount: i64| {
            select_chain(
                &chains,
                &facts(json!({"amount_halalas": amount})),
                &Facts::new(),
            )
            .map(|chain| chain.priority)
        };
        // Highest-priority matching chain wins; the inactive priority-99 chain is ignored.
        assert_eq!(pick(5_000_000), Some(20));
        assert_eq!(pick(200_000), Some(10));
        // Nothing specific matches → the fallback (no condition).
        assert_eq!(pick(1), Some(0));
        // Without a fallback and without a match → none.
        assert!(
            select_chain(
                &chains[1..],
                &facts(json!({"amount_halalas": 1})),
                &Facts::new()
            )
            .is_none()
        );
        // No chains at all → none.
        assert!(select_chain(&[], &Facts::new(), &Facts::new()).is_none());
    }

    #[test]
    fn steps_must_fit_their_actor() {
        let ok = StepSpec {
            actor: StepActor::DirectManager,
            membership_id: None,
            role_code: None,
            manager_level: Some(1),
            sla_days: 3,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        };
        assert!(validate_steps(std::slice::from_ref(&ok)).is_ok());
        // T-0236: the manager line up to the fifth level.
        for level in 1..=MAX_MANAGER_LEVEL {
            let up = StepSpec {
                manager_level: Some(level),
                ..ok.clone()
            };
            assert!(validate_steps(&[up]).is_ok(), "level {level}");
        }
        let zero = StepSpec {
            manager_level: Some(0),
            ..ok.clone()
        };
        assert!(validate_steps(&[zero]).is_err());
        let bad = vec![
            StepSpec {
                manager_level: Some(6),
                ..ok.clone()
            },
            StepSpec {
                actor: StepActor::Role,
                role_code: Some("HR Admin".into()),
                manager_level: None,
                ..ok.clone()
            },
            StepSpec {
                actor: StepActor::Person,
                manager_level: None,
                ..ok.clone()
            },
            StepSpec {
                sla_days: 91,
                ..ok.clone()
            },
        ];
        let fields: Vec<String> = validate_steps(&bad)
            .unwrap_err()
            .details
            .into_iter()
            .map(|d| d.field)
            .collect();
        assert_eq!(
            fields,
            [
                "steps[0].manager_level",
                "steps[1].role_code",
                "steps[2].actor",
                "steps[3].sla_days"
            ]
        );
        assert!(validate_steps(&[]).is_err());
    }

    #[test]
    fn automatic_steps_name_nobody_and_never_wait() {
        let auto = |actor| StepSpec {
            actor,
            membership_id: None,
            role_code: None,
            manager_level: None,
            sla_days: 0,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        };
        for actor in [StepActor::AutoApprove, StepActor::AutoReject] {
            assert!(actor.is_automatic());
            assert!(validate_steps(&[auto(actor)]).is_ok(), "{actor:?}");
        }
        assert!(!StepActor::DirectManager.is_automatic());
        let bad = vec![
            StepSpec {
                manager_level: Some(1),
                ..auto(StepActor::AutoApprove)
            },
            StepSpec {
                sla_days: 3,
                ..auto(StepActor::AutoReject)
            },
            StepSpec {
                if_no_actor: Some(IfNoActor::Skip),
                ..auto(StepActor::AutoApprove)
            },
        ];
        let found: Vec<(String, String)> = validate_steps(&bad)
            .unwrap_err()
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect();
        let expected = [
            ("steps[0].actor", "FIELDS_DO_NOT_MATCH_ACTOR"),
            ("steps[1].sla_days", NOT_FOR_AUTOMATIC_STEP),
            ("steps[2].if_no_actor", NOT_FOR_AUTOMATIC_STEP),
        ];
        assert_eq!(
            found,
            expected.map(|(field, code)| (field.to_owned(), code.to_owned()))
        );
        let parsed: StepSpec = serde_json::from_value(
            json!({"actor": "AUTO_REJECT", "sla_days": 0, "on_timeout": "ESCALATE"}),
        )
        .unwrap();
        assert_eq!(parsed.actor, StepActor::AutoReject);
    }

    #[test]
    fn reassign_names_its_employee_waits_and_never_goes_with_a_skip() {
        let to = Uuid::now_v7();
        let base = StepSpec {
            actor: StepActor::DirectManager,
            membership_id: None,
            role_code: None,
            manager_level: Some(1),
            sla_days: 3,
            on_timeout: OnTimeout::Reassign,
            if_no_actor: None,
            reassign_to_membership_id: Some(to),
        };
        assert!(validate_steps(std::slice::from_ref(&base)).is_ok());
        let bad = vec![
            // REASSIGN without its employee.
            StepSpec {
                reassign_to_membership_id: None,
                ..base.clone()
            },
            // Without a timeout it would never fire.
            StepSpec {
                sla_days: 0,
                ..base.clone()
            },
            // An employee named next to a skip: one or the other.
            StepSpec {
                on_timeout: OnTimeout::AutoSkip,
                ..base.clone()
            },
            StepSpec {
                on_timeout: OnTimeout::Escalate,
                ..base.clone()
            },
            // The system's own step never waits, so it hands nothing over.
            StepSpec {
                actor: StepActor::AutoApprove,
                manager_level: None,
                sla_days: 0,
                ..base.clone()
            },
        ];
        let found: Vec<(String, String)> = validate_steps(&bad)
            .unwrap_err()
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect();
        let expected = [
            ("steps[0].reassign_to_membership_id", REQUIRED),
            ("steps[1].sla_days", REQUIRED_FOR_REASSIGN),
            ("steps[2].reassign_to_membership_id", ONLY_FOR_REASSIGN),
            ("steps[3].reassign_to_membership_id", ONLY_FOR_REASSIGN),
            ("steps[4].on_timeout", NOT_FOR_AUTOMATIC_STEP),
        ];
        assert_eq!(
            found,
            expected.map(|(field, code)| (field.to_owned(), code.to_owned()))
        );
        // Stored JSON: the new value and field round-trip; older steps without it still read.
        let json = serde_json::to_value(&base).unwrap();
        assert_eq!(json["on_timeout"], "REASSIGN");
        assert_eq!(json["reassign_to_membership_id"], json!(to));
        assert_eq!(serde_json::from_value::<StepSpec>(json).unwrap(), base);
    }

    #[test]
    fn every_head_kind_names_nobody_and_has_its_row() {
        let head = |actor| StepSpec {
            actor,
            membership_id: None,
            role_code: None,
            manager_level: None,
            sla_days: 2,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: Some(IfNoActor::Skip),
            reassign_to_membership_id: None,
        };
        for (actor, code, of) in [
            (
                StepActor::DepartmentHead,
                "DEPARTMENT_HEAD",
                HeadOf::Department,
            ),
            (
                StepActor::MainDepartmentHead,
                "MAIN_DEPARTMENT_HEAD",
                HeadOf::MainDepartment,
            ),
            (StepActor::BranchManager, "BRANCH_MANAGER", HeadOf::Branch),
            (StepActor::AreaManager, "AREA_MANAGER", HeadOf::Area),
            (
                StepActor::BusinessUnitManager,
                "BUSINESS_UNIT_MANAGER",
                HeadOf::BusinessUnit,
            ),
            (StepActor::GroupManager, "GROUP_MANAGER", HeadOf::Group),
        ] {
            assert_eq!(actor.head_of(), Some(of));
            assert_eq!(serde_json::to_value(actor).unwrap(), json!(code));
            assert!(validate_steps(&[head(actor)]).is_ok(), "{actor:?}");
            let named = StepSpec {
                manager_level: Some(1),
                ..head(actor)
            };
            assert!(validate_steps(&[named]).is_err(), "{actor:?}");
        }
        let kinds = [
            StepActor::Person,
            StepActor::Role,
            StepActor::DirectManager,
            StepActor::DepartmentHead,
            StepActor::MainDepartmentHead,
            StepActor::BranchManager,
            StepActor::AreaManager,
            StepActor::BusinessUnitManager,
            StepActor::GroupManager,
            StepActor::AutoApprove,
            StepActor::AutoReject,
        ];
        // Every unit kind is answered by exactly one step kind.
        for of in HeadOf::ALL {
            let found = kinds.iter().filter(|kind| kind.head_of() == Some(of));
            assert_eq!(found.count(), 1, "{of:?}");
        }
    }

    #[test]
    fn step_json_round_trips_without_empty_fields() {
        let step: StepSpec = serde_json::from_value(
            json!({"actor": "ROLE", "role_code": "hr_admin", "sla_days": 2, "on_timeout": "AUTO_SKIP"}),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&step).unwrap(),
            json!({"actor": "ROLE", "role_code": "hr_admin", "sla_days": 2, "on_timeout": "AUTO_SKIP"})
        );
        assert!(
            serde_json::from_value::<StepSpec>(
                json!({"actor": "ROLE", "sla_days": 2, "on_timeout": "X"})
            )
            .is_err()
        );
    }
}
