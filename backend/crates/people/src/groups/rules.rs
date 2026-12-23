//! The rules of an employee group (T-0172) and their evaluation on one person: pure, no database.
//!
//! A DYNAMIC group has include rule sets and exclude rule sets. A rule set holds when ALL its
//! conditions hold; a person is a member when ANY include set holds and NO exclude set holds.
//! People named in the group come first: a person left out by name is never a member, a person
//! added by name is a member unless an exclude set or his name leaves him out (exclusion always
//! wins). A STATIC group has no rule sets: its members are the people added by name.
//!
//! Conditions read ids, codes, dates, counts and choice ids only. Nationality, sex, religion, salary
//! and health are not conditions (cards T-0172, T-0240: counsel first).

use std::collections::HashMap;

use chrono::NaiveDate;
use kernel::FieldError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::field_error;

pub(crate) const MAX_SETS: usize = 20;
pub(crate) const MAX_CONDITIONS: usize = 10;
pub(crate) const MAX_IDS: usize = 50;
pub(crate) const MAX_MONTHS: u16 = 600;
/// Choice ids one CUSTOM_FIELD condition may name.
pub(crate) const MAX_CHOICES: usize = 100;
/// The contract types a CONTRACT_TYPE condition may name (the `contracts.contract_type` codes).
pub(crate) const CONTRACT_TYPES: [&str; 2] = ["FIXED", "INDEFINITE"];

/// What a condition looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GroupConditionField {
    /// The employee's legal entity is one of `ids`.
    LegalEntity,
    /// The employee's org unit is one of `ids` or below one of them.
    OrgUnit,
    /// The employee's work location is one of `ids`.
    WorkLocation,
    /// The employee's position is one of `ids`.
    Position,
    /// The employee's direct manager is one of `ids` (employee ids).
    Manager,
    /// One of `ids` (employee ids) is above the employee in his reporting line, at any depth (T-0240).
    UnderEmployee,
    /// The employee's value of the company choice field `field_id` holds one of the choice ids in
    /// `values` (T-0240; SINGLE_CHOICE and MULTI_CHOICE fields only).
    CustomField,
    /// The type of the employee's latest contract is one of `values` (FIXED, INDEFINITE).
    ContractType,
    /// Full months since the hire date are at least `min` and at most `max`.
    ServiceMonths,
    /// `in_probation` = true: the probation of the latest contract has not ended today; false: it
    /// has ended, or there is none.
    Probation,
}

impl GroupConditionField {
    fn takes_ids(self) -> bool {
        matches!(
            self,
            GroupConditionField::LegalEntity
                | GroupConditionField::OrgUnit
                | GroupConditionField::WorkLocation
                | GroupConditionField::Position
                | GroupConditionField::Manager
                | GroupConditionField::UnderEmployee
        )
    }
}

/// One condition. Only the members its `field` reads are sent; the others stay empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GroupCondition {
    pub field: GroupConditionField,
    /// LEGAL_ENTITY, ORG_UNIT, WORK_LOCATION, POSITION, MANAGER, UNDER_EMPLOYEE: 1–50 ids of this
    /// company.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub ids: Vec<Uuid>,
    /// CONTRACT_TYPE: FIXED and/or INDEFINITE. CUSTOM_FIELD: 1–100 choice ids of the field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub values: Vec<String>,
    /// CUSTOM_FIELD: an active choice field of this company.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_id: Option<Uuid>,
    /// SERVICE_MONTHS: at least this many full months (0–600).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u16>,
    /// SERVICE_MONTHS: at most this many full months (0–600, not below `min`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u16>,
    /// PROBATION: true = in probation today, false = not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_probation: Option<bool>,
}

/// Conditions that must ALL hold (1–10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GroupRuleSet {
    pub conditions: Vec<GroupCondition>,
}

/// The rule sets of a group (empty for a STATIC group). Ids and codes only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GroupRules {
    /// A person matching ANY of these sets is a member (≤ 20).
    #[serde(default)]
    pub include: Vec<GroupRuleSet>,
    /// A person matching ANY of these sets is never a member, whatever else holds (≤ 20).
    #[serde(default)]
    pub exclude: Vec<GroupRuleSet>,
}

impl GroupRules {
    pub fn is_empty(&self) -> bool {
        self.include.is_empty() && self.exclude.is_empty()
    }

    /// Every condition with its field path, e.g. `rules.include[1].conditions[0]`.
    pub(crate) fn conditions(&self) -> impl Iterator<Item = (String, &GroupCondition)> {
        [("include", &self.include), ("exclude", &self.exclude)]
            .into_iter()
            .flat_map(|(side, sets)| {
                sets.iter().enumerate().flat_map(move |(s, set)| {
                    set.conditions
                        .iter()
                        .enumerate()
                        .map(move |(c, condition)| {
                            (format!("rules.{side}[{s}].conditions[{c}]"), condition)
                        })
                })
            })
    }

    /// The company fields the CUSTOM_FIELD conditions read, each once.
    pub(crate) fn custom_fields(&self) -> Vec<Uuid> {
        let mut fields: Vec<Uuid> = self
            .conditions()
            .filter(|(_, condition)| condition.field == GroupConditionField::CustomField)
            .filter_map(|(_, condition)| condition.field_id)
            .collect();
        fields.sort_unstable();
        fields.dedup();
        fields
    }

    /// Whether a condition reads the reporting line (UNDER_EMPLOYEE).
    pub(crate) fn reads_reporting_line(&self) -> bool {
        self.conditions()
            .any(|(_, condition)| condition.field == GroupConditionField::UnderEmployee)
    }

    /// Shape checks (sizes, the members each field takes, ranges). Whether the ids exist in the
    /// company is checked by the caller.
    pub(crate) fn problems(&self) -> Vec<FieldError> {
        let mut problems = Vec::new();
        for (side, sets) in [("include", &self.include), ("exclude", &self.exclude)] {
            if sets.len() > MAX_SETS {
                problems.push(field_error(format!("rules.{side}"), "TOO_MANY"));
            }
            for (s, set) in sets.iter().enumerate() {
                if set.conditions.is_empty() || set.conditions.len() > MAX_CONDITIONS {
                    problems.push(field_error(
                        format!("rules.{side}[{s}].conditions"),
                        "INVALID_VALUE",
                    ));
                }
            }
        }
        for (path, condition) in self.conditions() {
            problems.extend(condition_problems(&path, condition));
        }
        problems
    }
}

fn condition_problems(path: &str, condition: &GroupCondition) -> Vec<FieldError> {
    let mut problems = Vec::new();
    let field = condition.field;
    let mut fail = |member: &str, code: &str| {
        problems.push(field_error(format!("{path}.{member}"), code));
    };
    // Each field takes its own members; any other member is refused.
    if field.takes_ids() {
        if condition.ids.is_empty() || condition.ids.len() > MAX_IDS {
            fail("ids", "INVALID_VALUE");
        }
    } else if !condition.ids.is_empty() {
        fail("ids", "NOT_ALLOWED");
    }
    match field {
        GroupConditionField::ContractType => {
            let known = condition
                .values
                .iter()
                .all(|value| CONTRACT_TYPES.contains(&value.as_str()));
            if condition.values.is_empty()
                || condition.values.len() > CONTRACT_TYPES.len()
                || !known
            {
                fail("values", "INVALID_VALUE");
            }
        }
        GroupConditionField::CustomField => {
            let blank = condition.values.iter().any(|value| value.trim().is_empty());
            if condition.values.is_empty() || condition.values.len() > MAX_CHOICES || blank {
                fail("values", "INVALID_VALUE");
            }
        }
        _ if !condition.values.is_empty() => fail("values", "NOT_ALLOWED"),
        _ => {}
    }
    if field == GroupConditionField::CustomField {
        if condition.field_id.is_none() {
            fail("field_id", "REQUIRED");
        }
    } else if condition.field_id.is_some() {
        fail("field_id", "NOT_ALLOWED");
    }
    if field == GroupConditionField::ServiceMonths {
        let in_range = |months: Option<u16>| months.is_none_or(|m| m <= MAX_MONTHS);
        if condition.min.is_none() && condition.max.is_none() {
            fail("min", "REQUIRED");
        } else if !in_range(condition.min) || !in_range(condition.max) {
            fail("min", "OUT_OF_RANGE");
        } else if let (Some(min), Some(max)) = (condition.min, condition.max)
            && min > max
        {
            fail("max", "BEFORE_MIN");
        }
    } else {
        if condition.min.is_some() {
            fail("min", "NOT_ALLOWED");
        }
        if condition.max.is_some() {
            fail("max", "NOT_ALLOWED");
        }
    }
    if field == GroupConditionField::Probation {
        if condition.in_probation.is_none() {
            fail("in_probation", "REQUIRED");
        }
    } else if condition.in_probation.is_some() {
        fail("in_probation", "NOT_ALLOWED");
    }
    problems
}

/// How a person is named in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NamedMode {
    /// Added whatever the rules say (unless excluded).
    Include,
    /// Left out whatever anything else says.
    Exclude,
}

crate::common::db_text!(NamedMode {
    Include => "INCLUDE",
    Exclude => "EXCLUDE",
});

/// Today's facts of one ACTIVE employee, as the conditions read them. Ids, codes, dates and choice
/// ids only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Person {
    pub id: Uuid,
    pub legal_entity_id: Uuid,
    /// The org unit and every unit above it.
    pub org_units: Vec<Uuid>,
    pub work_location_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub manager_id: Option<Uuid>,
    pub hire_date: NaiveDate,
    /// Of the latest contract.
    pub contract_type: Option<String>,
    pub probation_end: Option<NaiveDate>,
    /// Everybody above him in the reporting line (manager, his manager, …); filled only when a
    /// condition reads it.
    pub managers_above: Vec<Uuid>,
    /// The choice ids he holds, per company field a condition reads (no entry = no value).
    pub choices: HashMap<Uuid, Vec<String>>,
}

/// Why a person is a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Added by name.
    Named,
    /// The include rule set at this index holds (the first one that does).
    RuleSet(usize),
}

impl GroupCondition {
    fn holds(&self, person: &Person, today: NaiveDate) -> bool {
        let one_of = |value: Option<Uuid>| value.is_some_and(|id| self.ids.contains(&id));
        match self.field {
            GroupConditionField::LegalEntity => self.ids.contains(&person.legal_entity_id),
            GroupConditionField::OrgUnit => person.org_units.iter().any(|u| self.ids.contains(u)),
            GroupConditionField::WorkLocation => one_of(person.work_location_id),
            GroupConditionField::Position => one_of(person.position_id),
            GroupConditionField::Manager => one_of(person.manager_id),
            GroupConditionField::UnderEmployee => {
                person.managers_above.iter().any(|m| self.ids.contains(m))
            }
            GroupConditionField::CustomField => self
                .field_id
                .and_then(|field| person.choices.get(&field))
                .is_some_and(|held| held.iter().any(|choice| self.values.contains(choice))),
            GroupConditionField::ContractType => person
                .contract_type
                .as_ref()
                .is_some_and(|kind| self.values.contains(kind)),
            GroupConditionField::ServiceMonths => {
                let months = approvals::audience::full_months(person.hire_date, today);
                self.min.is_none_or(|min| months >= i64::from(min))
                    && self.max.is_none_or(|max| months <= i64::from(max))
            }
            GroupConditionField::Probation => {
                let in_probation = person.probation_end.is_some_and(|end| today <= end);
                self.in_probation == Some(in_probation)
            }
        }
    }
}

impl GroupRuleSet {
    fn holds(&self, person: &Person, today: NaiveDate) -> bool {
        !self.conditions.is_empty() && self.conditions.iter().all(|c| c.holds(person, today))
    }
}

/// Is `person` a member of the group with `rules` and the people `named` in it, and why?
pub(crate) fn evaluate(
    rules: &GroupRules,
    named: &HashMap<Uuid, NamedMode>,
    person: &Person,
    today: NaiveDate,
) -> Option<Why> {
    let by_name = named.get(&person.id).copied();
    if by_name == Some(NamedMode::Exclude) || rules.exclude.iter().any(|s| s.holds(person, today)) {
        return None;
    }
    if by_name == Some(NamedMode::Include) {
        return Some(Why::Named);
    }
    rules
        .include
        .iter()
        .position(|set| set.holds(person, today))
        .map(Why::RuleSet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn person(units: Vec<Uuid>, hired: NaiveDate) -> Person {
        Person {
            id: Uuid::now_v7(),
            legal_entity_id: Uuid::now_v7(),
            org_units: units,
            work_location_id: None,
            position_id: None,
            manager_id: None,
            hire_date: hired,
            contract_type: Some("INDEFINITE".into()),
            probation_end: None,
            managers_above: Vec::new(),
            choices: HashMap::new(),
        }
    }

    fn condition(field: GroupConditionField) -> GroupCondition {
        GroupCondition {
            field,
            ids: Vec::new(),
            values: Vec::new(),
            min: None,
            max: None,
            in_probation: None,
            field_id: None,
        }
    }

    fn ids(field: GroupConditionField, ids: Vec<Uuid>) -> GroupCondition {
        GroupCondition {
            ids,
            ..condition(field)
        }
    }

    fn set(conditions: Vec<GroupCondition>) -> GroupRuleSet {
        GroupRuleSet { conditions }
    }

    /// "Warehouse staff in Jeddah past probation": unit (and below) AND location AND not in
    /// probation; OR anybody with at least 10 years.
    #[test]
    fn rule_sets_are_ored_and_their_conditions_anded() {
        let today = date(2026, 12, 20);
        let warehouse = Uuid::now_v7();
        let shelf = Uuid::now_v7();
        let jeddah = Uuid::now_v7();
        let rules = GroupRules {
            include: vec![
                set(vec![
                    ids(GroupConditionField::OrgUnit, vec![warehouse]),
                    ids(GroupConditionField::WorkLocation, vec![jeddah]),
                    GroupCondition {
                        in_probation: Some(false),
                        ..condition(GroupConditionField::Probation)
                    },
                ]),
                set(vec![GroupCondition {
                    min: Some(120),
                    ..condition(GroupConditionField::ServiceMonths)
                }]),
            ],
            exclude: Vec::new(),
        };
        assert!(rules.problems().is_empty());
        let named = HashMap::new();
        // Below the warehouse unit, in Jeddah, probation ended yesterday.
        let mut picker = person(vec![shelf, warehouse], date(2026, 6, 1));
        picker.work_location_id = Some(jeddah);
        picker.probation_end = Some(date(2026, 12, 19));
        assert_eq!(
            evaluate(&rules, &named, &picker, today),
            Some(Why::RuleSet(0))
        );
        // Still in probation today.
        picker.probation_end = Some(today);
        assert_eq!(evaluate(&rules, &named, &picker, today), None);
        // Elsewhere, but 10 years of service: the second set.
        let veteran = person(Vec::new(), date(2016, 12, 20));
        assert_eq!(
            evaluate(&rules, &named, &veteran, today),
            Some(Why::RuleSet(1))
        );
        let newcomer = person(Vec::new(), date(2017, 1, 1));
        assert_eq!(evaluate(&rules, &named, &newcomer, today), None);
    }

    #[test]
    fn exclusion_wins_over_every_inclusion() {
        let today = date(2026, 12, 20);
        let unit = Uuid::now_v7();
        let fixed = GroupCondition {
            values: vec!["FIXED".into()],
            ..condition(GroupConditionField::ContractType)
        };
        let rules = GroupRules {
            include: vec![set(vec![ids(GroupConditionField::OrgUnit, vec![unit])])],
            exclude: vec![set(vec![fixed])],
        };
        let mut member = person(vec![unit], date(2020, 1, 1));
        let mut named = HashMap::new();
        assert_eq!(
            evaluate(&rules, &named, &member, today),
            Some(Why::RuleSet(0))
        );
        // An exclude set beats the include set and a name.
        member.contract_type = Some("FIXED".into());
        assert_eq!(evaluate(&rules, &named, &member, today), None);
        named.insert(member.id, NamedMode::Include);
        assert_eq!(evaluate(&rules, &named, &member, today), None);
        // Added by name, no exclude set matches: member by name.
        member.contract_type = Some("INDEFINITE".into());
        assert_eq!(evaluate(&rules, &named, &member, today), Some(Why::Named));
        // Left out by name beats the matching include set.
        named.insert(member.id, NamedMode::Exclude);
        assert_eq!(evaluate(&rules, &named, &member, today), None);
        // An empty group has nobody, never everybody.
        let outsider = person(Vec::new(), date(2020, 1, 1));
        assert_eq!(
            evaluate(&GroupRules::default(), &HashMap::new(), &outsider, today),
            None
        );
    }

    #[test]
    fn each_field_takes_its_own_members_only() {
        let rules = GroupRules {
            include: vec![
                set(vec![
                    // ids missing
                    condition(GroupConditionField::Position),
                    // a value on an id field
                    GroupCondition {
                        values: vec!["FIXED".into()],
                        ..ids(GroupConditionField::Manager, vec![Uuid::now_v7()])
                    },
                    // unknown contract type
                    GroupCondition {
                        values: vec!["SEASONAL".into()],
                        ..condition(GroupConditionField::ContractType)
                    },
                    // min above max
                    GroupCondition {
                        min: Some(12),
                        max: Some(6),
                        ..condition(GroupConditionField::ServiceMonths)
                    },
                    // probation needs its flag
                    condition(GroupConditionField::Probation),
                ]),
                set(Vec::new()),
            ],
            exclude: Vec::new(),
        };
        let fields: Vec<String> = rules.problems().into_iter().map(|p| p.field).collect();
        assert_eq!(
            fields,
            [
                "rules.include[1].conditions",
                "rules.include[0].conditions[0].ids",
                "rules.include[0].conditions[1].values",
                "rules.include[0].conditions[2].values",
                "rules.include[0].conditions[3].max",
                "rules.include[0].conditions[4].in_probation",
            ]
        );
    }

    #[test]
    fn stored_rules_read_back_unchanged() {
        let rules = GroupRules {
            include: vec![set(vec![GroupCondition {
                min: Some(3),
                ..condition(GroupConditionField::ServiceMonths)
            }])],
            exclude: Vec::new(),
        };
        let json = serde_json::to_value(&rules).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "include": [{"conditions": [{"field": "SERVICE_MONTHS", "min": 3}]}],
                "exclude": []
            })
        );
        assert_eq!(serde_json::from_value::<GroupRules>(json).unwrap(), rules);
    }
    /// T-0240: "under this employee" reads the whole line above the person; a choice field holds
    /// when the person's value holds any named choice; both combine with the others as before.
    #[test]
    fn under_employee_and_choice_field_conditions() {
        let today = date(2026, 12, 21);
        let director = Uuid::now_v7();
        let shift_lead = Uuid::now_v7();
        let field = Uuid::now_v7();
        let rules = GroupRules {
            include: vec![set(vec![
                ids(GroupConditionField::UnderEmployee, vec![director]),
                GroupCondition {
                    field_id: Some(field),
                    values: vec!["night".into(), "weekend".into()],
                    ..condition(GroupConditionField::CustomField)
                },
            ])],
            exclude: Vec::new(),
        };
        assert!(rules.problems().is_empty());
        assert_eq!(rules.custom_fields(), vec![field]);
        assert!(rules.reads_reporting_line());
        let named = HashMap::new();
        // Two levels below the director, holding the night choice (among others).
        let mut picker = person(Vec::new(), date(2020, 1, 1));
        picker.managers_above = vec![shift_lead, director];
        picker
            .choices
            .insert(field, vec!["day".into(), "night".into()]);
        assert_eq!(
            evaluate(&rules, &named, &picker, today),
            Some(Why::RuleSet(0))
        );
        // Another choice only; no value at all; a value of another field.
        picker.choices.insert(field, vec!["day".into()]);
        assert_eq!(evaluate(&rules, &named, &picker, today), None);
        picker.choices.clear();
        picker.choices.insert(Uuid::now_v7(), vec!["night".into()]);
        assert_eq!(evaluate(&rules, &named, &picker, today), None);
        // Outside the director's line.
        picker.choices.insert(field, vec!["night".into()]);
        picker.managers_above = vec![shift_lead];
        assert_eq!(evaluate(&rules, &named, &picker, today), None);
    }

    #[test]
    fn new_conditions_take_their_own_members_only() {
        let rules = GroupRules {
            include: vec![set(vec![
                // ids missing
                condition(GroupConditionField::UnderEmployee),
                // field missing, no choice
                condition(GroupConditionField::CustomField),
                // a field id on another field
                GroupCondition {
                    field_id: Some(Uuid::now_v7()),
                    ..ids(GroupConditionField::Position, vec![Uuid::now_v7()])
                },
                // a blank choice
                GroupCondition {
                    field_id: Some(Uuid::now_v7()),
                    values: vec![" ".into()],
                    ..condition(GroupConditionField::CustomField)
                },
            ])],
            exclude: Vec::new(),
        };
        let fields: Vec<(String, String)> = rules
            .problems()
            .into_iter()
            .map(|p| (p.field, p.code))
            .collect();
        let expected = [
            ("rules.include[0].conditions[0].ids", "INVALID_VALUE"),
            ("rules.include[0].conditions[1].values", "INVALID_VALUE"),
            ("rules.include[0].conditions[1].field_id", "REQUIRED"),
            ("rules.include[0].conditions[2].field_id", "NOT_ALLOWED"),
            ("rules.include[0].conditions[3].values", "INVALID_VALUE"),
        ];
        assert_eq!(
            fields,
            expected.map(|(field, code)| (field.to_owned(), code.to_owned()))
        );
    }
}
