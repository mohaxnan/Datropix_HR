//! Which people of a run its summary is about (T-0280 S5): the facts the run table is filtered by, as [`crate::payslips`] sends
//! them, so by the record of each person today. A payslip stores no department, so a run of an earlier month is filtered by
//! today's record too.
//!
//! Every filter that is given has to hold, each for one of its values; none = everybody.

use std::collections::HashSet;

use db::TenantTx;
use kernel::AppError;
use people::contracts::EmploymentKind;
use people::payroll::PayrollRowFacts;
use uuid::Uuid;

use crate::invalid;
use crate::one_calculation::Calculation;
use crate::payslips::{PaymentDestination, PaymentMethod};

/// Values of one filter.
const MAX_VALUES: usize = 100;
/// The value for "not recorded".
const NONE: &str = "NONE";
const NON_SAUDI: &str = "NON_SAUDI";
const SAUDI: &str = "SAU";

/// The filters as they were sent: values separated by commas.
#[derive(Debug, Clone, Default)]
pub struct RunPeopleText {
    pub department_id: Option<String>,
    pub location_id: Option<String>,
    pub job_title_id: Option<String>,
    pub nationality: Option<String>,
    pub payment: Option<String>,
    pub employment_kind: Option<String>,
    pub business_unit_id: Option<String>,
    /// REGISTERED, NOT_REGISTERED.
    pub insurance: Option<String>,
}

/// What a request calls its filters, for the field of a refusal.
pub(crate) struct FilterNames {
    pub department: &'static str,
    pub location: &'static str,
    pub job_title: &'static str,
    pub payment: &'static str,
    pub employment_kind: &'static str,
    pub business_unit: &'static str,
    pub insurance: &'static str,
}

const SUMMARY_NAMES: FilterNames = FilterNames {
    department: "department_id",
    location: "location_id",
    job_title: "job_title_id",
    payment: "payment",
    employment_kind: "employment_kind",
    business_unit: "business_unit_id",
    insurance: "insurance",
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum NationalityIs {
    Code(String),
    NonSaudi,
    NotRecorded,
}

/// How somebody is paid, as the run table says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaidBy {
    BankTransfer,
    NoBankAccount,
    Cash,
}

/// The filters read. An empty list does not filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunPeople {
    /// `None` in a list = nobody set one.
    departments: Vec<Option<Uuid>>,
    locations: Vec<Option<Uuid>>,
    job_titles: Vec<Option<Uuid>>,
    nationalities: Vec<NationalityIs>,
    payments: Vec<PaidBy>,
    employment_kinds: Vec<EmploymentKind>,
    business_units: Vec<Option<Uuid>>,
    /// The wage registered at GOSI is recorded in his file, or is not.
    insured: Vec<bool>,
}

impl RunPeople {
    /// 400 on the name of the filter: INVALID_VALUE (also an empty one), TOO_MANY.
    pub fn read(text: &RunPeopleText) -> Result<Self, AppError> {
        Self::read_named(text, &SUMMARY_NAMES)
    }

    /// [`Self::read`] for a request that calls the filters otherwise.
    pub(crate) fn read_named(text: &RunPeopleText, names: &FilterNames) -> Result<Self, AppError> {
        Ok(RunPeople {
            departments: values(names.department, text.department_id.as_deref(), id_or_none)?,
            locations: values(names.location, text.location_id.as_deref(), id_or_none)?,
            job_titles: values(names.job_title, text.job_title_id.as_deref(), id_or_none)?,
            nationalities: values("nationality", text.nationality.as_deref(), nationality)?,
            payments: values(
                names.payment,
                text.payment.as_deref(),
                |value| match value {
                    "BANK_TRANSFER" => Some(PaidBy::BankTransfer),
                    "NO_BANK_ACCOUNT" => Some(PaidBy::NoBankAccount),
                    "CASH" => Some(PaidBy::Cash),
                    _ => None,
                },
            )?,
            employment_kinds: values(
                names.employment_kind,
                text.employment_kind.as_deref(),
                |value| {
                    [EmploymentKind::FullTime, EmploymentKind::PartTime]
                        .into_iter()
                        .find(|kind| kind.db_value() == value)
                },
            )?,
            business_units: values(
                names.business_unit,
                text.business_unit_id.as_deref(),
                id_or_none,
            )?,
            insured: values(
                names.insurance,
                text.insurance.as_deref(),
                |value| match value {
                    "REGISTERED" => Some(true),
                    "NOT_REGISTERED" => Some(false),
                    _ => None,
                },
            )?,
        })
    }

    pub(crate) fn everybody(&self) -> bool {
        *self == RunPeople::default()
    }

    /// The departments, the work places and the business units that are asked for.
    pub(crate) fn places(&self) -> (Vec<Uuid>, Vec<Uuid>, Vec<Uuid>) {
        let ids = |list: &[Option<Uuid>]| list.iter().flatten().copied().collect();
        (
            ids(&self.departments),
            ids(&self.locations),
            ids(&self.business_units),
        )
    }

    pub(crate) fn has(&self, person: &PayrollRowFacts) -> bool {
        let paid = match PaymentDestination::of(person.salary_destination, person.account_complete)
        {
            PaymentDestination::Cash => PaidBy::Cash,
            destination => match destination.method() {
                PaymentMethod::BankTransfer => PaidBy::BankTransfer,
                PaymentMethod::NoBankAccount => PaidBy::NoBankAccount,
            },
        };
        let recorded = !person.nationality.is_empty();
        one_of(&self.departments, |id| *id == person.org_unit_id)
            && one_of(&self.locations, |id| *id == person.work_location_id)
            && one_of(&self.job_titles, |id| *id == person.job_title_id)
            && one_of(&self.nationalities, |is| match is {
                NationalityIs::Code(code) => *code == person.nationality,
                NationalityIs::NonSaudi => recorded && person.nationality != SAUDI,
                NationalityIs::NotRecorded => !recorded,
            })
            && one_of(&self.payments, |by| *by == paid)
            && one_of(&self.employment_kinds, |kind| {
                Some(*kind) == person.employment_kind
            })
            && one_of(&self.business_units, |id| *id == person.business_unit_id)
            && one_of(&self.insured, |is| *is == person.insurance_registered)
    }

    /// Leaves only these people in `calculation`.
    pub(crate) async fn keep(
        &self,
        tx: &mut TenantTx,
        calculation: &mut Calculation,
    ) -> Result<(), AppError> {
        if self.everybody() {
            return Ok(());
        }
        let ids: Vec<Uuid> = calculation
            .payslips
            .iter()
            .map(|slip| slip.employee_id)
            .collect();
        let found: HashSet<Uuid> = people::payroll::row_facts(tx, &ids)
            .await?
            .iter()
            .filter(|person| self.has(person))
            .map(|person| person.employee_id)
            .collect();
        calculation
            .payslips
            .retain(|slip| found.contains(&slip.employee_id));
        calculation.left_out.retain(|id, _| found.contains(id));
        Ok(())
    }
}

fn one_of<T>(values: &[T], is: impl Fn(&T) -> bool) -> bool {
    values.is_empty() || values.iter().any(is)
}

pub(crate) fn values<T>(
    field: &str,
    text: Option<&str>,
    read: impl Fn(&str) -> Option<T>,
) -> Result<Vec<T>, AppError> {
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    if text.split(',').count() > MAX_VALUES {
        return Err(invalid(field, "TOO_MANY"));
    }
    text.split(',')
        .map(|value| read(value.trim()).ok_or_else(|| invalid(field, "INVALID_VALUE")))
        .collect()
}

fn id_or_none(value: &str) -> Option<Option<Uuid>> {
    if value == NONE {
        return Some(None);
    }
    value.parse().ok().map(Some)
}

fn nationality(value: &str) -> Option<NationalityIs> {
    match value {
        NONE => Some(NationalityIs::NotRecorded),
        NON_SAUDI => Some(NationalityIs::NonSaudi),
        code if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) => {
            Some(NationalityIs::Code(code.to_owned()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_filter_is_read_or_named() {
        let id = Uuid::now_v7();
        let text = RunPeopleText {
            department_id: Some(format!("{id}, NONE")),
            nationality: Some("SAU,NON_SAUDI".into()),
            payment: Some("CASH".into()),
            employment_kind: Some("PART_TIME".into()),
            ..Default::default()
        };
        let read = RunPeople::read(&text).unwrap();
        assert_eq!(read.departments, [Some(id), None]);
        assert_eq!(read.nationalities.len(), 2);
        assert!(!read.everybody());
        assert!(
            RunPeople::read(&RunPeopleText::default())
                .unwrap()
                .everybody()
        );
        let refused = |text: RunPeopleText| {
            let error = RunPeople::read(&text).unwrap_err();
            (
                error.details[0].field.clone(),
                error.details[0].code.clone(),
            )
        };
        let bad = |field: &str, code: &str| (field.to_owned(), code.to_owned());
        let empty = RunPeopleText {
            location_id: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(refused(empty), bad("location_id", "INVALID_VALUE"));
        let small = RunPeopleText {
            nationality: Some("sau".into()),
            ..Default::default()
        };
        assert_eq!(refused(small), bad("nationality", "INVALID_VALUE"));
        let many = RunPeopleText {
            job_title_id: Some(["NONE"; MAX_VALUES + 1].join(",")),
            ..Default::default()
        };
        assert_eq!(refused(many), bad("job_title_id", "TOO_MANY"));
    }
}
