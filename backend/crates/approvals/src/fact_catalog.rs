//! The catalogue of condition facts (T-0236 slice 6, A2): every fact a path condition may read, with
//! its value type and the operators that fit it. One list serves the designer's pickers
//! ([`of_type`]) and the check on save ([`problems`]), so the screen never offers what the server
//! would refuse and the server never stores a fact nothing carries.
//!
//! Three sources:
//! - `employee.*`: [`EMPLOYEE_FACTS`], the facts of the person the request is about. They are the
//!   facts an employee group may read (people `GroupConditionField`) and nothing beyond them: ids,
//!   codes, a count of months and a yes/no. No nationality, sex, religion, wage or health.
//!   The org port ([`crate::org::OrgDirectory::facts`]) must answer exactly these keys.
//! - `request.*` of a built-in type: [`BUILTIN_FACTS`], one row per fact its module sends
//!   ([`crate::kinds`], `condition_facts`; a unit test holds the two lists together).
//! - `request.*` of a company type: the form fields a condition can read, and the engine's own
//!   facts ([`crate::condition::SYSTEM_REQUEST_FACTS`]) on every type.
//!
//! What is checked on save: an `employee.*` leaf on every type, a `request.*` leaf on a built-in
//! type. A form field of a company type keeps its own check when the type is published
//! (`designer::condition_fits`), because the path is written while the form is still a draft.

use chrono::{NaiveDate, NaiveTime};
use kernel::FieldError;
use serde::Serialize;
use uuid::Uuid;

use crate::condition::{Condition, Facts, Leaf, ON_BEHALF, Op, Operand, Scalar, Source};
use crate::field_error;
use crate::form::{FieldType, FormField};

use FactValueType::{Amount, Date, Month, Number, ShareBp, Text, Time};

/// How the value of a fact is read. The wire value is text, an integer or a yes/no
/// ([`crate::condition::Facts`]); this says what it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FactValueType {
    /// A whole number (days, minutes, months, people).
    Number,
    /// Money in halalas (integer).
    Amount,
    /// A share in basis points (integer, 10000 = all).
    ShareBp,
    /// true / false.
    YesNo,
    /// One code of a closed list (`options`, or the list `reference` names).
    Code,
    /// The id of a record of this company (`reference` says which).
    Reference,
    /// A civil day `YYYY-MM-DD`.
    Date,
    /// A month `YYYY-MM`.
    Month,
    /// A time of day `HH:MM`.
    Time,
    /// Free or joined text: only "is present" / "is empty" can be asked.
    Text,
    /// Several record ids at once (the groups he is in, the units above him): "has one of" /
    /// "has none of" a list (`reference` says which records).
    ReferenceList,
}

/// The record a REFERENCE or company-defined CODE points at: where the screen reads its choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FactReference {
    LegalEntity,
    /// Exactly this unit (not the units below it).
    OrgUnit,
    WorkLocation,
    Position,
    /// An employee id (the direct manager).
    Employee,
    /// The code of a leave type of this company.
    LeaveType,
    /// The code of a violation of the company's list.
    Violation,
    /// The loan a change request is about.
    Loan,
    /// An employee group of this company.
    EmployeeGroup,
}

/// A condition operator. On the wire it is the text a leaf takes in `op` ([`FactOperator::wire`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactOperator {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    In,
    NotIn,
    IsSet,
    IsNotSet,
    HasAny,
    HasNone,
}

impl FactOperator {
    /// As a condition leaf writes it: `eq`, `not_in`, `is_set` …
    pub fn wire(self) -> &'static str {
        match self {
            FactOperator::Eq => "eq",
            FactOperator::Ne => "ne",
            FactOperator::Lt => "lt",
            FactOperator::Lte => "lte",
            FactOperator::Gt => "gt",
            FactOperator::Gte => "gte",
            FactOperator::In => "in",
            FactOperator::NotIn => "not_in",
            FactOperator::IsSet => "is_set",
            FactOperator::IsNotSet => "is_not_set",
            FactOperator::HasAny => "has_any",
            FactOperator::HasNone => "has_none",
        }
    }

    fn of(op: Op) -> FactOperator {
        match op {
            Op::Eq => FactOperator::Eq,
            Op::Ne => FactOperator::Ne,
            Op::Lt => FactOperator::Lt,
            Op::Lte => FactOperator::Lte,
            Op::Gt => FactOperator::Gt,
            Op::Gte => FactOperator::Gte,
            Op::In => FactOperator::In,
            Op::NotIn => FactOperator::NotIn,
            Op::IsSet => FactOperator::IsSet,
            Op::IsNotSet => FactOperator::IsNotSet,
            Op::HasAny => FactOperator::HasAny,
            Op::HasNone => FactOperator::HasNone,
        }
    }
}

const PRESENCE: &[FactOperator] = &[FactOperator::IsSet, FactOperator::IsNotSet];
const MEMBERSHIP: &[FactOperator] = &[
    FactOperator::HasAny,
    FactOperator::HasNone,
    FactOperator::IsSet,
    FactOperator::IsNotSet,
];
/// A list the engine fills only for the ids a condition names: nothing can be said about the
/// whole list, so presence is not offered.
const NAMED_ONLY: &[FactOperator] = &[FactOperator::HasAny, FactOperator::HasNone];
const EQUALITY: &[FactOperator] = &[
    FactOperator::Eq,
    FactOperator::Ne,
    FactOperator::IsSet,
    FactOperator::IsNotSet,
];
const LIST: &[FactOperator] = &[
    FactOperator::Eq,
    FactOperator::Ne,
    FactOperator::In,
    FactOperator::NotIn,
    FactOperator::IsSet,
    FactOperator::IsNotSet,
];
const RANGE: &[FactOperator] = &[
    FactOperator::Eq,
    FactOperator::Ne,
    FactOperator::Lt,
    FactOperator::Lte,
    FactOperator::Gt,
    FactOperator::Gte,
    FactOperator::IsSet,
    FactOperator::IsNotSet,
];
const ORDERED: &[FactOperator] = &[
    FactOperator::Eq,
    FactOperator::Ne,
    FactOperator::Lt,
    FactOperator::Lte,
    FactOperator::Gt,
    FactOperator::Gte,
    FactOperator::In,
    FactOperator::NotIn,
    FactOperator::IsSet,
    FactOperator::IsNotSet,
];

impl FactValueType {
    /// The operators that fit a value of this type: a range for what has an order, a list for codes
    /// and ids, yes/no for a yes/no, presence for everything.
    pub fn operators(self) -> &'static [FactOperator] {
        match self {
            FactValueType::Number | FactValueType::Amount | FactValueType::ShareBp => ORDERED,
            FactValueType::Date | FactValueType::Month | FactValueType::Time => RANGE,
            FactValueType::Code | FactValueType::Reference => LIST,
            FactValueType::YesNo => EQUALITY,
            FactValueType::Text => PRESENCE,
            FactValueType::ReferenceList => MEMBERSHIP,
        }
    }

    /// Is `value` a value of this type as a condition writes it?
    fn takes(self, value: &Scalar, reference: Option<FactReference>) -> bool {
        match (self, value) {
            (
                FactValueType::Number | FactValueType::Amount | FactValueType::ShareBp,
                Scalar::Int(_),
            ) => true,
            (FactValueType::YesNo, Scalar::Bool(_)) => true,
            (FactValueType::Code, Scalar::Text(text)) => !text.is_empty(),
            (FactValueType::Reference, Scalar::Text(text)) => {
                // A record id; the codes of a leave type or a violation are the company's own text.
                matches!(
                    reference,
                    Some(FactReference::LeaveType | FactReference::Violation)
                ) && !text.is_empty()
                    || Uuid::try_parse(text).is_ok()
            }
            (FactValueType::ReferenceList, Scalar::Text(text)) => Uuid::try_parse(text).is_ok(),
            (FactValueType::Date, Scalar::Text(text)) => {
                text.len() == 10 && NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
            }
            (FactValueType::Month, Scalar::Text(text)) => {
                text.len() == 7
                    && NaiveDate::parse_from_str(&format!("{text}-01"), "%Y-%m-%d").is_ok()
            }
            (FactValueType::Time, Scalar::Text(text)) => {
                text.len() == 5 && NaiveTime::parse_from_str(text, "%H:%M").is_ok()
            }
            _ => false,
        }
    }
}

/// One fact of a fixed list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FactDef {
    pub key: &'static str,
    pub value_type: FactValueType,
    pub reference: Option<FactReference>,
    /// The codes of a CODE fact whose list is fixed in the code (empty: see `reference`).
    pub options: &'static [&'static str],
}

impl FactDef {
    /// The operators a leaf on this fact may use: those of its type, except `employee.group_ids`,
    /// which is asked only about named groups (`has_any` / `has_none`). The engine reads the
    /// membership of the groups the candidate paths name and of no other ([`employee_facts`]), so
    /// "is in no group at all" has no true answer: it would hold for everybody.
    pub fn operators(&self) -> &'static [FactOperator] {
        if self.key == GROUP_IDS && self.value_type == FactValueType::ReferenceList {
            NAMED_ONLY
        } else {
            self.value_type.operators()
        }
    }
}

const fn fact(key: &'static str, value_type: FactValueType) -> FactDef {
    FactDef {
        key,
        value_type,
        reference: None,
        options: &[],
    }
}

const fn code(key: &'static str, options: &'static [&'static str]) -> FactDef {
    FactDef {
        key,
        value_type: FactValueType::Code,
        reference: None,
        options,
    }
}

const fn reference(key: &'static str, to: FactReference) -> FactDef {
    FactDef {
        key,
        value_type: FactValueType::Reference,
        reference: Some(to),
        options: &[],
    }
}

const fn reference_list(key: &'static str, to: FactReference) -> FactDef {
    FactDef {
        key,
        value_type: FactValueType::ReferenceList,
        reference: Some(to),
        options: &[],
    }
}

/// The `contracts.contract_type` codes (people `groups::rules::CONTRACT_TYPES`).
pub const CONTRACT_TYPES: &[&str] = &["FIXED", "INDEFINITE"];

/// `employee.*`: what a condition may ask about the person the request is about, as of the day the
/// path is chosen. The same facts an employee group may read; a fact the person does not have (no
/// work location, no contract) is absent, so only `is_not_set` holds on it.
pub const EMPLOYEE_FACTS: &[FactDef] = &[
    reference("legal_entity_id", FactReference::LegalEntity),
    reference("org_unit_id", FactReference::OrgUnit),
    reference("work_location_id", FactReference::WorkLocation),
    reference("position_id", FactReference::Position),
    reference("manager_id", FactReference::Employee),
    code("contract_type", CONTRACT_TYPES),
    // Full months since the hire date.
    fact("service_months", FactValueType::Number),
    // The probation of the latest contract has not ended.
    fact("in_probation", FactValueType::YesNo),
    // His unit and every unit above it: "in this unit or below it" = has_any [unit].
    reference_list("org_unit_ids", FactReference::OrgUnit),
    // Everybody above him in the reporting line, at any depth: "under this employee".
    reference_list("manager_ids_above", FactReference::Employee),
    // The employee groups he is a member of on that day. Not from the org port's facts: the engine
    // asks the port about the groups the conditions name ([`employee_facts`]).
    reference_list(GROUP_IDS, FactReference::EmployeeGroup),
];

/// `employee.group_ids`: the fact the engine fills from the groups the conditions name.
pub const GROUP_IDS: &str = "group_ids";

/// The group ids the `employee.group_ids` leaves of `condition` name (as written; not yet checked).
pub fn groups_named(condition: &Condition) -> Vec<Uuid> {
    match condition {
        Condition::All(items) | Condition::Any(items) => {
            items.iter().flat_map(groups_named).collect()
        }
        Condition::Leaf(leaf) if leaf.source == Source::Employee && leaf.key == GROUP_IDS => {
            match &leaf.value {
                Operand::List(values) => values
                    .iter()
                    .filter_map(|value| match value {
                        Scalar::Text(text) => Uuid::try_parse(text).ok(),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            }
        }
        Condition::Leaf(_) => Vec::new(),
    }
}

/// The `employee.*` facts of `subject_ref` on `today` for choosing among `conditions`: the org
/// port's facts, plus `group_ids` = those of the groups the conditions name that he is a member of
/// (one read through [`crate::org::OrgDirectory::group_members`], none when no condition names a
/// group). A group that no longer exists has no member.
pub async fn employee_facts<'a>(
    engine: &crate::Approvals,
    tx: &mut db::TenantTx,
    subject_ref: Uuid,
    today: NaiveDate,
    conditions: impl IntoIterator<Item = &'a Condition>,
) -> Result<Facts, kernel::AppError> {
    let mut facts = engine.org.facts(tx, subject_ref, today).await?;
    let mut groups: Vec<Uuid> = conditions.into_iter().flat_map(groups_named).collect();
    groups.sort_unstable();
    groups.dedup();
    if !groups.is_empty() {
        let members = engine
            .org
            .group_members(tx, &groups, Some(subject_ref), today)
            .await?;
        let mut held: Vec<String> = members
            .iter()
            .filter(|(_, people)| people.contains(&subject_ref))
            .map(|(group, _)| group.to_string())
            .collect();
        held.sort_unstable();
        facts.insert(
            GROUP_IDS.to_owned(),
            serde_json::Value::Array(held.into_iter().map(serde_json::Value::String).collect()),
        );
    }
    Ok(facts)
}

/// `request.*` of every built-in type: (type code, its facts in the order its module sends them).
pub const BUILTIN_FACTS: &[(&str, &[FactDef])] = &[
    (
        "leave",
        &[
            reference("leave_type_code", FactReference::LeaveType),
            fact("days", Number),
        ],
    ),
    ("attendance_correction", &[fact("work_date", Date)]),
    (
        "short_absence",
        &[
            fact("work_date", Date),
            fact("from_time", Time),
            fact("to_time", Time),
            fact("minutes", Number),
            fact("month_minutes", Number),
            fact("limit_minutes", Number),
        ],
    ),
    (
        "overtime_request",
        &[
            fact("work_date", Date),
            fact("minutes", Number),
            fact("worked_minutes", Number),
        ],
    ),
    (
        "time.device_binding",
        &[code("platform", &["IOS", "ANDROID"]), fact("label", Text)],
    ),
    // The monthly attendance sheet sent for review (T-0244 S6): one month, its legal entity and how many
    // people the sheet counts. Nobody is named and no minute is sent.
    (
        "attendance_review",
        &[
            fact("month", Text),
            fact("legal_entity_name_ar", Text),
            fact("legal_entity_name_en", Text),
            fact("employee_count", Number),
            fact("pay_group_name_ar", Text),
            fact("pay_group_name_en", Text),
            fact("left_out", FactValueType::YesNo),
            fact("days_with_punches", Number),
        ],
    ),
    (
        "business_trip",
        &[
            fact("city", Text),
            fact("first_day", Date),
            fact("last_day", Date),
            // From the first day to the last, both counted.
            fact("days", Number),
            // Several codes joined by commas.
            fact("allowances", Text),
        ],
    ),
    (
        "flight_ticket",
        &[
            fact("ticket_year", Number),
            // His own and those of his family.
            fact("ticket_count", Number),
            fact("family_members", Number),
            fact("hire_date", Date),
            // When it was asked for: a locked run of that year has a flight ticket of his.
            fact("ticket_paid_this_year", FactValueType::YesNo),
        ],
    ),
    (
        "payroll_run",
        &[
            // One month, or several joined by commas.
            fact("month", Text),
            fact("legal_entity_name_ar", Text),
            fact("legal_entity_name_en", Text),
            fact("employee_count", Number),
            fact("gross_total", Amount),
            fact("deduction_total", Amount),
            fact("net_total", Amount),
            fact("left_out_people", Number),
            fact("paid_net_total", Amount),
            fact("earlier_salary_people", Number),
            fact("earlier_salary_total", Amount),
            fact("above_half_count", Number),
            fact("above_half_total", Amount),
            fact("outside_run_people", Number),
            fact("outside_run_total", Amount),
            fact("outside_run_excess_people", Number),
            fact("outside_run_excess", Amount),
            fact("attendance_left_out_people", Number),
            fact("attendance_left_out_days", Number),
            fact("attendance_unconfirmed_people", Number),
            fact("attendance_unconfirmed_sheets", Number),
            fact("attendance_unconfirmed_overtime_minutes", Number),
            fact("raises_without_past_count", Number),
        ],
    ),
    (
        "loan",
        &[
            code("kind", &["LOAN", "ADVANCE"]),
            fact("principal", Amount),
            fact("installment_count", Number),
            // The largest installment (q1030-1).
            fact("monthly_amount", Amount),
            fact("first_month", Month),
            fact("installment_share_bp", ShareBp),
            code(
                "installment_share_band",
                &[
                    "WITHIN_LIMIT",
                    "ABOVE_LIMIT",
                    "UP_TO_A_THIRD",
                    "ABOVE_A_THIRD",
                ],
            ),
            // Several codes joined by commas.
            fact("warnings", Text),
        ],
    ),
    (
        "loan_change",
        &[
            code("kind", &["POSTPONE", "RESCHEDULE", "SETTLE"]),
            reference("loan_id", FactReference::Loan),
            // Several months joined by commas.
            fact("months", Text),
            fact("postponed_amount", Amount),
            fact("from_month", Month),
            fact("last_month", Month),
            fact("installment_count", Number),
            fact("monthly_amount", Amount),
            fact("settle_amount", Amount),
            code(
                "effect",
                &["FULL", "FEWER_INSTALLMENTS", "SMALLER_INSTALLMENTS"],
            ),
            fact("intended_on", Date),
        ],
    ),
    (
        "eos_settlement",
        &[
            code(
                "termination_type",
                &[
                    "CONTRACT_END",
                    "EMPLOYER_TERMINATION",
                    "ART_80_DISMISSAL",
                    "ART_81_EMPLOYEE_EXIT",
                    "RESIGNATION",
                    "RETIREMENT",
                    "DEATH",
                    "FORCE_MAJEURE",
                    "RESIGNATION_ART_87",
                    "ART_77_UNLAWFUL",
                    "PROBATION",
                    "MUTUAL_AGREEMENT",
                    "CLOSURE",
                ],
            ),
            fact("service_days", Number),
            fact("net_amount", Amount),
            fact("award_below_calculated", Amount),
            fact("leave_below_calculated", Amount),
            fact("award_calculated", Amount),
            fact("award_edited", Amount),
            fact("leave_calculated", Amount),
            fact("leave_edited", Amount),
            fact("settlement_additions", Amount),
            fact("settlement_additions_outside", Amount),
            fact("settlement_deductions", Amount),
            fact("attendance_to_pay", Amount),
            fact("attendance_to_take", Amount),
            fact("attendance_days_left_out", Number),
            fact("attendance_left_out_to_pay", Amount),
            fact("attendance_left_out_to_take", Amount),
            fact("salary_to_pay", Amount),
            fact("salary_to_take", Amount),
            fact("salary_months_left_out", Number),
            fact("salary_months_skipped", Number),
            fact("award_by_formula", Amount),
            fact("award_raised_to_rules", Amount),
            fact("leave_by_formula", Amount),
            fact("leave_raised_to_rules", Amount),
            fact("compensation_by_formula", Amount),
            fact("compensation_raised_to_rules", Amount),
            fact("formulas_not_worked_out", Number),
            fact("earlier_months_paid_less", Amount),
            fact("earlier_months_in_settlement", Number),
            fact("earlier_months_paid_outside", Number),
        ],
    ),
    (
        "custody_request",
        &[
            code("kind", &["ISSUE", "RETURN"]),
            code(
                "category",
                &[
                    "LAPTOP",
                    "PHONE",
                    "VEHICLE",
                    "ACCESS_CARD",
                    "SIM_CARD",
                    "KEY",
                    "TOOL",
                    "UNIFORM",
                    "OTHER",
                ],
            ),
        ],
    ),
    (
        "letter",
        &[
            code(
                "letter_type",
                &[
                    "SALARY_CERTIFICATE",
                    "EXPERIENCE",
                    "NOC",
                    "EMBASSY",
                    "SALARY_TRANSFER",
                ],
            ),
            code("language", &["AR", "EN"]),
        ],
    ),
    (
        "discipline_penalty",
        &[
            reference("violation_code", FactReference::Violation),
            fact("occurrence", Number),
            code(
                "penalty_kind",
                &[
                    "WRITTEN_WARNING",
                    "DEDUCTION",
                    "SUSPENSION",
                    "DISMISSAL_WITH_AWARD",
                    "DISMISSAL_WITHOUT_AWARD",
                    "WITHHOLD_RAISE",
                    "DEFER_PROMOTION",
                ],
            ),
            fact("deduction_amount", Amount),
        ],
    ),
    // What a manager reported (T-0299). What he wrote is not here on purpose: a path chosen by it would tell it.
    (
        "violation_report",
        &[
            reference("violation_code", FactReference::Violation),
            // What a company starts with; the api shows the company's own list instead (T-0327), and a condition takes any code.
            code("severity", &["LOW", "MEDIUM", "HIGH"]),
        ],
    ),
    // The employee's own resignation (T-0257). The reason he gives is not here on purpose: a path
    // chosen by it would tell the reason to people who may not read it.
    (
        "resignation",
        &[
            fact("last_working_day", Date),
            fact("notice_required_days", Number),
            fact("notice_given_days", Number),
            fact("notice_shortfall_days", Number),
        ],
    ),
    // A change of an approved leave (T-0153). `days` = the dates the leave grows or shrinks by. `pay_may_differ` = a changed
    // day was in a locked pay run when the change was sent.
    (
        "leave_change",
        &[
            fact("leave_request_id", Text),
            code(
                "kind",
                &["CANCEL", "EARLY_RETURN", "EXTEND", "CONFIRM_RETURN"],
            ),
            reference("leave_type_code", FactReference::LeaveType),
            fact("days", Number),
            fact("start_date", Date),
            fact("end_date_before", Date),
            fact("end_date_after", Date),
            fact("return_date", Date),
            fact("pay_may_differ", FactValueType::YesNo),
        ],
    ),
];

/// The engine's own fact on every type: someone other than the person filed the request.
const ON_BEHALF_FACT: FactDef = fact(ON_BEHALF, FactValueType::YesNo);

/// The typed facts of the built-in type `code`; `None` for any other type.
pub fn builtin(code: &str) -> Option<&'static [FactDef]> {
    BUILTIN_FACTS
        .iter()
        .find(|(kind, _)| *kind == code)
        .map(|(_, facts)| *facts)
}

/// Where a fact is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FactSource {
    /// `request.*`: the request itself.
    Request,
    /// `employee.*`: the person the request is about.
    Employee,
}

/// One choice of a CODE fact. A form field's choice carries its labels; a built-in code is worded by
/// the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FactOption {
    pub code: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub label_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub label_en: Option<String>,
}

/// One fact a condition of this request type may read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ConditionFact {
    /// As written in a condition leaf: `request.days`, `employee.work_location_id`.
    pub field: String,
    pub source: FactSource,
    pub key: String,
    pub value_type: FactValueType,
    /// The operators a leaf on this fact may use, as its `op` writes them: `eq`, `ne`, `lt`, `lte`,
    /// `gt`, `gte`, `in`, `not_in`, `is_set`, `is_not_set`.
    pub operators: Vec<String>,
    /// REFERENCE, or a CODE of a company list: which records the value names.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<FactReference>,
    /// The choices of a CODE fact with a fixed list (empty otherwise).
    pub options: Vec<FactOption>,
    /// A form field of a company type: its kind (DATE = days from the day of sending, DATE_RANGE =
    /// days of the period). Null for every other fact.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub field_type: Option<FieldType>,
    /// A form field: its labels. Null for the fixed facts, which the screen words.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub label_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub label_en: Option<String>,
}

/// The facts a condition of one request type may read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ConditionFactCatalogue {
    pub facts: Vec<ConditionFact>,
    /// A company type without a form: its requests carry whatever names the sender gives, so a
    /// `request.*` name outside this list is accepted too (and holds only when a request has it).
    pub open_request_facts: bool,
}

fn wire(value_type: FactValueType) -> Vec<String> {
    value_type
        .operators()
        .iter()
        .map(|operator| operator.wire().to_owned())
        .collect()
}

impl ConditionFact {
    fn fixed(source: FactSource, def: &FactDef) -> ConditionFact {
        let prefix = match source {
            FactSource::Request => "request",
            FactSource::Employee => "employee",
        };
        ConditionFact {
            field: format!("{prefix}.{}", def.key),
            source,
            key: def.key.to_owned(),
            value_type: def.value_type,
            operators: def
                .operators()
                .iter()
                .map(|operator| operator.wire().to_owned())
                .collect(),
            reference: def.reference,
            options: def
                .options
                .iter()
                .map(|code| FactOption {
                    code: (*code).to_owned(),
                    label_ar: None,
                    label_en: None,
                })
                .collect(),
            field_type: None,
            label_ar: None,
            label_en: None,
        }
    }

    /// A form field a condition can read; `None` for the other field kinds.
    fn of_field(field: &FormField) -> Option<ConditionFact> {
        let value_type = match field.field_type {
            FieldType::Number | FieldType::Date | FieldType::DateRange => FactValueType::Number,
            FieldType::Amount => FactValueType::Amount,
            FieldType::SingleChoice => FactValueType::Code,
            FieldType::YesNo => FactValueType::YesNo,
            _ => return None,
        };
        Some(ConditionFact {
            field: format!("request.{}", field.key()),
            source: FactSource::Request,
            key: field.key().to_owned(),
            value_type,
            operators: wire(value_type),
            reference: None,
            options: field
                .options
                .iter()
                .filter_map(|option| {
                    Some(FactOption {
                        code: option.code.clone()?,
                        label_ar: Some(option.label_ar.clone()),
                        label_en: Some(option.label_en.clone()),
                    })
                })
                .collect(),
            field_type: Some(field.field_type),
            label_ar: Some(field.label_ar.clone()),
            label_en: Some(field.label_en.clone()),
        })
    }
}

/// The catalogue of a request type: `code` and `module` as stored, `fields` = the form a new path
/// is written against (the draft, else the published one; empty for a built-in type).
pub fn of_type(code: &str, module: Option<&str>, fields: &[FormField]) -> ConditionFactCatalogue {
    let mut facts = Vec::new();
    if let Some(builtin) = builtin(code) {
        facts.extend(
            builtin
                .iter()
                .map(|def| ConditionFact::fixed(FactSource::Request, def)),
        );
    }
    facts.extend(fields.iter().filter_map(ConditionFact::of_field));
    facts.push(ConditionFact::fixed(FactSource::Request, &ON_BEHALF_FACT));
    facts.extend(
        EMPLOYEE_FACTS
            .iter()
            .map(|def| ConditionFact::fixed(FactSource::Employee, def)),
    );
    ConditionFactCatalogue {
        facts,
        open_request_facts: builtin(code).is_none() && module.is_none() && fields.is_empty(),
    }
}

/// What is wrong with `condition` on the request type `code`, by leaf path (`condition.all[1].op`):
/// `field` UNKNOWN_FACT (nothing carries it), `op` NOT_FOR_THIS_FACT (the operator does not fit its
/// type), `value` INVALID_VALUE (not a value of its type). Checked: every `employee.*` leaf; the
/// `request.*` leaves of a built-in type. Never echoes a value.
pub fn problems(code: &str, condition: &Condition) -> Vec<FieldError> {
    let mut found = Vec::new();
    walk(condition, "condition", builtin(code), &mut found);
    found
}

fn walk(
    condition: &Condition,
    path: &str,
    builtin: Option<&'static [FactDef]>,
    found: &mut Vec<FieldError>,
) {
    let (key, items) = match condition {
        Condition::All(items) => ("all", items),
        Condition::Any(items) => ("any", items),
        Condition::Leaf(leaf) => {
            let known = match leaf.source {
                Source::Employee => Some(EMPLOYEE_FACTS),
                Source::Request => builtin,
                Source::Result => None,
            };
            if let Some(known) = known {
                leaf_problems(leaf, path, known, found);
            }
            return;
        }
    };
    for (i, item) in items.iter().enumerate() {
        walk(item, &format!("{path}.{key}[{i}]"), builtin, found);
    }
}

fn leaf_problems(leaf: &Leaf, path: &str, known: &[FactDef], found: &mut Vec<FieldError>) {
    let def = if leaf.source == Source::Request && leaf.key == ON_BEHALF {
        Some(&ON_BEHALF_FACT)
    } else {
        known.iter().find(|def| def.key == leaf.key)
    };
    let Some(def) = def else {
        found.push(field_error(format!("{path}.field"), "UNKNOWN_FACT"));
        return;
    };
    if !def.operators().contains(&FactOperator::of(leaf.op)) {
        found.push(field_error(format!("{path}.op"), "NOT_FOR_THIS_FACT"));
        return;
    }
    let fits = match &leaf.value {
        Operand::None => true,
        Operand::One(value) => def.value_type.takes(value, def.reference),
        Operand::List(values) => values
            .iter()
            .all(|value| def.value_type.takes(value, def.reference)),
    };
    if !fits {
        found.push(field_error(format!("{path}.value"), "INVALID_VALUE"));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The typed list and the names each module sends are one list.
    #[test]
    fn every_builtin_fact_has_its_type_and_nothing_else_has_one() {
        assert_eq!(BUILTIN_FACTS.len(), crate::kinds::REQUEST_KINDS.len());
        for kind in crate::kinds::REQUEST_KINDS {
            let typed: Vec<&str> = builtin(kind.code)
                .unwrap_or_else(|| panic!("{} has no typed facts", kind.code))
                .iter()
                .map(|def| def.key)
                .collect();
            assert_eq!(typed, kind.condition_facts, "{}", kind.code);
        }
        assert_eq!(builtin("expense_claim"), None);
    }

    #[test]
    fn a_fixed_code_fact_lists_its_codes_and_only_a_code_fact_does() {
        let all = BUILTIN_FACTS
            .iter()
            .flat_map(|(_, facts)| facts.iter())
            .chain(EMPLOYEE_FACTS);
        for def in all {
            match def.value_type {
                FactValueType::Code => assert!(!def.options.is_empty(), "{}", def.key),
                FactValueType::Reference | FactValueType::ReferenceList => {
                    assert!(def.reference.is_some(), "{}", def.key)
                }
                _ => assert!(
                    def.options.is_empty() && def.reference.is_none(),
                    "{}",
                    def.key
                ),
            }
        }
    }

    fn check(code: &str, condition: Value) -> Vec<(String, String)> {
        problems(code, &Condition::parse(&condition).unwrap())
            .into_iter()
            .map(|problem| (problem.field, problem.code))
            .collect()
    }

    fn leaf(field: &str, op: &str, value: Value) -> Value {
        if value.is_null() {
            json!({"field": field, "op": op})
        } else {
            json!({"field": field, "op": op, "value": value})
        }
    }

    #[test]
    fn every_fact_of_the_catalogue_can_be_asked_with_each_of_its_operators() {
        let sample = |fact: &ConditionFact| -> Value {
            match fact.value_type {
                FactValueType::Number | FactValueType::Amount | FactValueType::ShareBp => json!(3),
                FactValueType::YesNo => json!(true),
                FactValueType::Code => json!(fact.options[0].code),
                FactValueType::Reference => match fact.reference {
                    Some(FactReference::LeaveType | FactReference::Violation) => json!("annual"),
                    _ => json!(Uuid::now_v7().to_string()),
                },
                FactValueType::Date => json!("2026-12-28"),
                FactValueType::Month => json!("2026-12"),
                FactValueType::Time => json!("07:30"),
                FactValueType::Text => Value::Null,
                FactValueType::ReferenceList => json!(Uuid::now_v7().to_string()),
            }
        };
        for kind in crate::kinds::REQUEST_KINDS {
            let catalogue = of_type(kind.code, Some(kind.module), &[]);
            assert!(!catalogue.open_request_facts);
            for fact in &catalogue.facts {
                assert!(!fact.operators.is_empty(), "{}", fact.field);
                for op in &fact.operators {
                    let value = match op.as_str() {
                        "is_set" | "is_not_set" => Value::Null,
                        "in" | "not_in" | "has_any" | "has_none" => json!([sample(fact)]),
                        _ => sample(fact),
                    };
                    assert_eq!(
                        check(kind.code, leaf(&fact.field, op, value)),
                        [],
                        "{} {} {op}",
                        kind.code,
                        fact.field
                    );
                }
            }
        }
    }

    /// T-0257: the reason of a resignation is not a condition fact, in any spelling of the question.
    #[test]
    fn the_reason_of_a_resignation_cannot_choose_a_path() {
        for (op, value) in [
            ("eq", json!("PERSONAL")),
            ("in", json!(["PERSONAL", "OTHER"])),
            ("is_set", Value::Null),
        ] {
            assert_eq!(
                check("resignation", leaf("request.reason_code", op, value)),
                [("condition.field".to_owned(), "UNKNOWN_FACT".to_owned())]
            );
        }
        let nested = json!({"all": [
            leaf("request.notice_shortfall_days", "gt", json!(0)),
            {"any": [leaf("request.reason_note", "is_set", Value::Null)]},
        ]});
        assert_eq!(
            check("resignation", nested),
            [(
                "condition.all[1].any[0].field".to_owned(),
                "UNKNOWN_FACT".to_owned()
            )]
        );
        assert_eq!(
            check(
                "resignation",
                leaf("request.notice_shortfall_days", "gt", json!(0))
            ),
            []
        );
    }

    #[test]
    fn a_fact_outside_the_catalogue_a_wrong_operator_and_a_wrong_value_are_refused() {
        let refused = |code: &str, condition: Value, field: &str, problem: &str| {
            assert_eq!(
                check(code, condition),
                [(field.to_owned(), problem.to_owned())]
            );
        };
        // Nothing carries it: a misspelled fact, a fact of another type, a fact of nobody.
        refused(
            "leave",
            leaf("request.dayz", "gt", json!(5)),
            "condition.field",
            "UNKNOWN_FACT",
        );
        refused(
            "leave",
            leaf("request.principal", "gt", json!(5)),
            "condition.field",
            "UNKNOWN_FACT",
        );
        for outside in ["grade", "nationality", "gender", "religion", "basic_salary"] {
            refused(
                "leave",
                leaf(&format!("employee.{outside}"), "is_set", Value::Null),
                "condition.field",
                "UNKNOWN_FACT",
            );
        }
        // The operator does not fit the type.
        refused(
            "leave",
            leaf("employee.in_probation", "in", json!([true])),
            "condition.op",
            "NOT_FOR_THIS_FACT",
        );
        refused(
            "loan",
            leaf("request.warnings", "eq", json!("ONE_ACTIVE")),
            "condition.op",
            "NOT_FOR_THIS_FACT",
        );
        refused(
            "leave",
            leaf("employee.work_location_id", "lt", json!("x")),
            "condition.op",
            "NOT_FOR_THIS_FACT",
        );
        // The value is not one of its type.
        refused(
            "leave",
            leaf("request.days", "gt", json!("five")),
            "condition.value",
            "INVALID_VALUE",
        );
        refused(
            "leave",
            leaf("employee.org_unit_id", "eq", json!("warehouse")),
            "condition.value",
            "INVALID_VALUE",
        );
        refused(
            "leave",
            leaf("employee.service_months", "eq", json!(true)),
            "condition.value",
            "INVALID_VALUE",
        );
        refused(
            "loan",
            leaf("request.first_month", "gte", json!("2026-13")),
            "condition.value",
            "INVALID_VALUE",
        );
        refused(
            "short_absence",
            leaf("request.from_time", "lt", json!("7:30")),
            "condition.value",
            "INVALID_VALUE",
        );
        refused(
            "attendance_correction",
            leaf("request.work_date", "lt", json!("28-12-2026")),
            "condition.value",
            "INVALID_VALUE",
        );
        refused(
            "leave",
            leaf("request.on_behalf", "eq", json!("yes")),
            "condition.value",
            "INVALID_VALUE",
        );
        // The path of a nested leaf, and every problem at once.
        let unit = Uuid::now_v7().to_string();
        assert_eq!(
            check(
                "leave",
                json!({"all": [
                    leaf("employee.org_unit_id", "in", json!([unit])),
                    {"any": [leaf("request.days", "gt", json!(5)), leaf("employee.grade", "eq", json!("g7"))]},
                    leaf("request.days", "in", json!([1, "2"])),
                ]})
            ),
            [
                (
                    "condition.all[1].any[1].field".to_owned(),
                    "UNKNOWN_FACT".to_owned()
                ),
                (
                    "condition.all[2].value".to_owned(),
                    "INVALID_VALUE".to_owned()
                ),
            ]
        );
    }

    /// A company type: its form fields are left to the publish check, `employee.*` is checked.
    #[test]
    fn a_company_type_reads_its_form_and_the_employee_facts() {
        let form: Vec<FormField> = serde_json::from_value(json!([
            {"key": "f1", "field_type": "AMOUNT", "label_ar": "المبلغ", "label_en": "Amount"},
            {"key": "f2", "field_type": "SINGLE_CHOICE", "label_ar": "النوع", "label_en": "Kind",
             "options": [{"code": "o1", "label_ar": "سفر", "label_en": "Travel"},
                         {"code": "o2", "label_ar": "تدريب", "label_en": "Training"}]},
            {"key": "f3", "field_type": "LONG_TEXT", "label_ar": "السبب", "label_en": "Reason"},
            {"key": "f4", "field_type": "DATE_RANGE", "label_ar": "المدة", "label_en": "Period"}
        ]))
        .unwrap();
        let catalogue = of_type("expense_claim", None, &form);
        assert!(!catalogue.open_request_facts);
        let fields: Vec<&str> = catalogue
            .facts
            .iter()
            .map(|fact| fact.field.as_str())
            .collect();
        assert_eq!(
            fields[..4],
            [
                "request.f1",
                "request.f2",
                "request.f4",
                "request.on_behalf"
            ]
        );
        assert_eq!(fields.len(), 4 + EMPLOYEE_FACTS.len());
        let kind = &catalogue.facts[1];
        assert_eq!(kind.value_type, FactValueType::Code);
        assert_eq!(kind.field_type, Some(FieldType::SingleChoice));
        assert_eq!(kind.label_en.as_deref(), Some("Kind"));
        assert_eq!(kind.options[1].code, "o2");
        assert_eq!(kind.options[1].label_ar.as_deref(), Some("تدريب"));
        assert_eq!(catalogue.facts[2].value_type, FactValueType::Number);
        // No form at all: the requests carry any name.
        assert!(of_type("general", None, &[]).open_request_facts);
        assert!(!of_type("general", Some("training"), &[]).open_request_facts);
        // On save: the form names are not judged here, the employee facts are.
        assert_eq!(
            check("expense_claim", leaf("request.f9", "gt", json!(1))),
            []
        );
        assert_eq!(
            check("expense_claim", leaf("employee.grade", "eq", json!("g7"))),
            [("condition.field".to_owned(), "UNKNOWN_FACT".to_owned())]
        );
    }

    #[test]
    fn the_wire_names_of_the_operators_are_those_a_leaf_takes() {
        for operator in ORDERED.iter().chain(MEMBERSHIP) {
            let op = operator.wire();
            let parsed = Condition::parse(&match operator {
                FactOperator::IsSet | FactOperator::IsNotSet => {
                    json!({"field": "request.x", "op": op})
                }
                FactOperator::In
                | FactOperator::NotIn
                | FactOperator::HasAny
                | FactOperator::HasNone => {
                    json!({"field": "request.x", "op": op, "value": [1]})
                }
                _ => json!({"field": "request.x", "op": op, "value": 1}),
            });
            let Ok(Condition::Leaf(leaf)) = parsed else {
                panic!("{op} is not an operator of a leaf");
            };
            assert_eq!(FactOperator::of(leaf.op), *operator);
        }
    }

    /// A list fact takes only "has one of" / "has none of" and presence, and ids only; a single
    /// value fact never takes them.
    #[test]
    fn a_list_fact_takes_membership_operators_and_ids_only() {
        let group = Uuid::now_v7().to_string();
        assert_eq!(
            check(
                "leave",
                leaf("employee.group_ids", "has_any", json!([group]))
            ),
            []
        );
        assert_eq!(
            check(
                "leave",
                leaf("employee.org_unit_ids", "has_none", json!([group]))
            ),
            []
        );
        for (condition, field, problem) in [
            (
                leaf("employee.group_ids", "in", json!([group])),
                "condition.op",
                "NOT_FOR_THIS_FACT",
            ),
            (
                leaf("employee.group_ids", "eq", json!(group)),
                "condition.op",
                "NOT_FOR_THIS_FACT",
            ),
            // Review B1 of #914: the engine knows only the groups a path names, so "in no group at
            // all" / "in some group" cannot be asked (it would hold for everybody / nobody).
            (
                json!({"field": "employee.group_ids", "op": "is_set"}),
                "condition.op",
                "NOT_FOR_THIS_FACT",
            ),
            (
                json!({"field": "employee.group_ids", "op": "is_not_set"}),
                "condition.op",
                "NOT_FOR_THIS_FACT",
            ),
            (
                leaf("employee.org_unit_id", "has_any", json!([group])),
                "condition.op",
                "NOT_FOR_THIS_FACT",
            ),
            (
                leaf("request.days", "has_any", json!([3])),
                "condition.op",
                "NOT_FOR_THIS_FACT",
            ),
            (
                leaf("employee.manager_ids_above", "has_any", json!(["boss"])),
                "condition.value",
                "INVALID_VALUE",
            ),
        ] {
            assert_eq!(
                check("leave", condition),
                [(field.to_owned(), problem.to_owned())]
            );
        }
        let named = Condition::parse(&json!({"all": [
            leaf("employee.group_ids", "has_any", json!([group])),
            {"any": [leaf("employee.group_ids", "has_none", json!([group, "x"])),
                     leaf("employee.org_unit_ids", "has_any", json!([Uuid::now_v7().to_string()]))]}
        ]}))
        .unwrap();
        let id = Uuid::try_parse(&group).unwrap();
        assert_eq!(groups_named(&named), [id, id]);
    }
}
