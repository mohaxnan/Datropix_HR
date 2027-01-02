//! What social insurance takes of each employee in the month his pay group runs next (T-0291 S-B): the list "employees and social
//! insurance" and the rows of its file. Nothing is written but the audit events.
//!
//! - **What the list says is what the run takes.** The month is that of the group's next run
//!   ([`crate::pay_group_members::NextMonths`]), the people and their facts come from the reader of the runs
//!   ([`people::payroll::employees_for_period`]), the law, the rates and the doubts from [`crate::gosi::in_month`], the amounts from
//!   [`crate::calc::GosiTerms::contribution`]. No rule of the insurance stands here.
//! - **Who reads it.** `payroll.run.read` for the company, or a role in a pay group for the people that group pays; the file
//!   needs `payroll.run.export`, or a role that exports. The masked identity number only for a reader of every employee file
//!   (`people.employee.read`), as on the payslip, and audited.
//! - An employee who starts after that month is not in it, as he is not in that run.

use std::collections::{BTreeSet, HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Money, PageInfo, PageRequest};
use people::payroll::PayrollEmployee;
use people::payroll_details::GosiCase;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::gosi::{
    self, GosiBasis, GosiBranchRate, GosiRate, GosiReduction, GosiRegime, InsuredMonth,
};
use crate::group_rights::{GroupRight, groups_with, holds};
use crate::open_payments::{matches, needle};
use crate::pay_group_members::{NextMonths, page_of};
use crate::{Payroll, ensure_setup, invalid};

pub const PEOPLE_EXPORTED: Action = Action::new("payroll.insurance.export_people");

/// Employees in one file.
pub const MAX_ROWS: usize = 20_000;

/// Whose citizen an employee is, as social insurance tells people apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NationalityGroup {
    Saudi,
    /// Another state of the Gulf Cooperation Council.
    Gcc,
    Other,
}

impl NationalityGroup {
    fn of(person: &PayrollEmployee) -> Self {
        if person.nationality == "SAU" {
            NationalityGroup::Saudi
        } else if person.is_gcc_national() {
            NationalityGroup::Gcc
        } else {
            NationalityGroup::Other
        }
    }
}

/// What somebody should look at. The first five say why `basis` is ASSUMED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InsuranceIssue {
    RegistrationAssumed,
    RegimeAssumed,
    PensionAge,
    PensionerUsualShares,
    GccUnverified,
    NoBirthDate,
    WageDiffers,
    NoContract,
    NoRate,
}

/// The filter on a recorded yes or no.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RegisteredFilter {
    Yes,
    No,
    NotRecorded,
}

/// The filter on the recorded case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CaseFilter {
    Active,
    Pensioner,
    NotRecorded,
}

/// Whom to list; every filter that is given must hold.
#[derive(Debug, Clone, Default)]
pub struct InsuranceFilter {
    pub legal_entity_id: Option<Uuid>,
    /// Part of the name or the employee number.
    pub q: Option<String>,
    pub nationality_group: Option<NationalityGroup>,
    pub regime: Option<GosiRegime>,
    pub registered: Option<RegisteredFilter>,
    pub basis: Option<GosiBasis>,
    pub case: Option<CaseFilter>,
    pub issue: Option<InsuranceIssue>,
}

/// One employee and his social insurance in the month his pay group runs next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InsurancePerson {
    pub employee: EmployeeRef,
    pub legal_entity_id: Uuid,
    /// The group that pays him in `month`.
    pub pay_group_id: Uuid,
    /// `YYYY-MM`: the month the row is about, the next run of that group.
    pub month: String,
    /// ISO 3166-1 alpha-3.
    pub nationality: String,
    pub nationality_group: NationalityGroup,
    /// National ID, else iqama, masked to its last 4. Null when none is recorded, when it cannot be read, and for a reader
    /// without people.employee.read for the whole company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub id_number: Option<String>,
    /// Whole years on the last day of `month`; null without a birth date.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub age: Option<i32>,
    pub regime: GosiRegime,
    pub basis: GosiBasis,
    /// As recorded for `month`; null = not recorded, he counts as registered.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub registered: Option<bool>,
    /// As recorded for `month`; null = not recorded.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub case: Option<GosiCase>,
    /// What of the usual shares is left out; null = nothing.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reduction: Option<GosiReduction>,
    /// The rate version the shares come from; null when nothing is taken.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_rate_id: Option<Uuid>,
    /// Basis points; 0 = no share. The three rates are null when nothing can be said: no contract in `month`, or no rate version.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_rate_bp: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employer_rate_bp: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub total_rate_bp: Option<i32>,
    /// What the rates are made of; empty when nothing is taken, or the version was entered without a split.
    pub branches: Vec<GosiBranchRate>,
    /// The wage both shares are counted from, for his days of `month` (halalas); null when nothing is taken.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub insurable_wage: Option<Money>,
    /// The fixed monthly commission in that wage, as entered for a full month (halalas); null when none counts.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub insurable_commission: Option<Money>,
    /// What the run will take from him (halalas); null as `insurable_wage`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_share: Option<Money>,
    /// What the run will count for the employer (halalas); null as `insurable_wage`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employer_share: Option<Money>,
    pub issues: Vec<InsuranceIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InsurancePersonPage {
    /// How many match, on all pages.
    pub total: i64,
    /// By employee number.
    pub items: Vec<InsurancePerson>,
    pub page: PageInfo,
}

/// An employee in the month his group runs next.
struct Listed {
    person: PayrollEmployee,
    group: Uuid,
    month: (NaiveDate, NaiveDate),
    /// His fixed monthly commission, as the run of that month reads it.
    commission: i64,
}

/// Everybody the next runs pay, in one legal entity or all of them, each once; only `seen` groups when given.
///
/// Who changes group between two open months can be in the next run of both, and then the later month counts; or in neither,
/// and then it is the first month in which his group of that month has not been run.
async fn listed(
    module: &Payroll,
    tx: &mut TenantTx,
    legal_entity_id: Option<Uuid>,
    seen: Option<&[Uuid]>,
) -> Result<Vec<Listed>, AppError> {
    let mut groups = crate::pay_groups::all(tx, legal_entity_id).await?;
    // No run can be opened for a group that is turned off.
    groups.retain(|group| group.active);
    let ids: Vec<Uuid> = groups.iter().map(|group| group.id).collect();
    let next = NextMonths::of(tx, &ids, module.today()).await?;
    let running: HashSet<Uuid> = ids.into_iter().collect();
    let months: BTreeSet<(Uuid, NaiveDate)> = groups
        .iter()
        .map(|group| (group.legal_entity_id, next.month(group.id)))
        .collect();
    let mut in_run: HashMap<Uuid, Listed> = HashMap::new();
    let mut between: HashMap<Uuid, Listed> = HashMap::new();
    for (entity, from) in months {
        let to = from
            .checked_add_months(Months::new(1))
            .and_then(|day| day.pred_opt())
            .ok_or_else(AppError::internal)?;
        let people = people::payroll::employees_for_period(tx, entity, from, to, None).await?;
        let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
        let places = crate::pay_groups::employee_groups_at(tx, entity, from, &ids).await?;
        let last_days = crate::components::last_paid_days(&people, to);
        let recurring = crate::components::recurring_on(tx, &last_days).await?;
        for person in people {
            let Some(group) = places.get(&person.id).filter(|id| running.contains(*id)) else {
                continue;
            };
            let (id, runs) = (person.id, next.month(*group));
            let one = Listed {
                commission: gosi::commission_in(recurring.get(&id)),
                person,
                group: *group,
                month: (from, to),
            };
            if runs == from {
                in_run.insert(id, one);
            } else if runs < from {
                between.entry(id).or_insert(one);
            }
        }
    }
    between.retain(|id, _| !in_run.contains_key(id));
    let mut all: Vec<Listed> = in_run
        .into_values()
        .chain(between.into_values())
        .filter(|one| seen.is_none_or(|seen| seen.contains(&one.group)))
        .collect();
    all.sort_by_cached_key(|one| (one.person.employee_code.clone(), one.person.id));
    Ok(all)
}

/// `registered_wage` = the wage HR copied from the record at GOSI, when there is one.
fn issues_of(
    person: &PayrollEmployee,
    insured: &InsuredMonth,
    registered_wage: Option<i64>,
) -> Vec<InsuranceIssue> {
    let insurance = &insured.insurance;
    let doubts = insurance.doubts;
    let taken = insurance.reduction != Some(GosiReduction::NotRegistered);
    // A full month: the record at GOSI knows no part month. Equal to the contract, or to what the bounds make of it, is no difference.
    let wage_differs = person
        .contract
        .zip(insurance.terms)
        .zip(registered_wage)
        .is_some_and(|((contract, terms), recorded)| {
            let wage = contract.basic_salary + contract.housing_allowance;
            recorded != wage + terms.commission && recorded != terms.contribution(wage, 1, 1).wage
        });
    [
        (InsuranceIssue::RegistrationAssumed, doubts.registration),
        (InsuranceIssue::RegimeAssumed, doubts.law),
        (InsuranceIssue::PensionAge, doubts.pension_age),
        (InsuranceIssue::PensionerUsualShares, doubts.pensioner),
        (InsuranceIssue::GccUnverified, doubts.gcc),
        (
            InsuranceIssue::NoBirthDate,
            taken && insured.regime != GosiRegime::NonSaudi && person.birth_date.is_none(),
        ),
        (InsuranceIssue::WageDiffers, wage_differs),
        (InsuranceIssue::NoContract, person.contract.is_none()),
        (InsuranceIssue::NoRate, taken && insurance.terms.is_none()),
    ]
    .into_iter()
    .filter_map(|(issue, is_so)| is_so.then_some(issue))
    .collect()
}

fn row_of(
    rates: &[GosiRate],
    one: Listed,
    employee: EmployeeRef,
    registered_wage: Option<i64>,
) -> InsurancePerson {
    let (from, to) = one.month;
    let person = one.person;
    let insured = gosi::in_month(rates, &person, one.month, one.commission);
    let issues = issues_of(&person, &insured, registered_wage);
    let insurance = insured.insurance;
    let terms = insurance.terms.filter(|_| person.contract.is_some());
    let taken = person.contract.zip(terms).map(|(contract, terms)| {
        terms.contribution(
            contract.basic_salary + contract.housing_allowance,
            gosi::employed_days(&person, one.month),
            (to - from).num_days() + 1,
        )
    });
    let not_registered = insurance.reduction == Some(GosiReduction::NotRegistered);
    let rates_bp = match terms {
        Some(terms) => Some((terms.employee_rate_bp, terms.employer_rate_bp)),
        None => (not_registered && person.contract.is_some()).then_some((0, 0)),
    };
    InsurancePerson {
        nationality_group: NationalityGroup::of(&person),
        legal_entity_id: person.legal_entity_id,
        pay_group_id: one.group,
        month: from.format("%Y-%m").to_string(),
        id_number: None,
        age: person
            .birth_date
            .and_then(|born| to.years_since(born))
            .and_then(|years| i32::try_from(years).ok()),
        regime: insured.regime,
        basis: insurance.basis,
        registered: person.gosi_registered,
        case: person.gosi_case,
        reduction: insurance.reduction,
        gosi_rate_id: terms.and_then(|_| gosi::version_of(rates, insured.regime, &insurance, to)),
        employee_rate_bp: rates_bp.map(|(employee, _)| employee),
        employer_rate_bp: rates_bp.map(|(_, employer)| employer),
        total_rate_bp: rates_bp.map(|(employee, employer)| employee + employer),
        branches: insured.branches,
        insurable_wage: taken.map(|taken| Money::from_halalas(taken.wage)),
        insurable_commission: terms
            .filter(|terms| terms.commission > 0)
            .map(|terms| Money::from_halalas(terms.commission)),
        employee_share: taken.map(|taken| Money::from_halalas(taken.employee)),
        employer_share: taken.map(|taken| Money::from_halalas(taken.employer)),
        issues,
        nationality: person.nationality,
        employee,
    }
}

impl InsuranceFilter {
    /// Everything but the legal entity and the search.
    fn has(&self, row: &InsurancePerson) -> bool {
        let registered = match row.registered {
            Some(true) => RegisteredFilter::Yes,
            Some(false) => RegisteredFilter::No,
            None => RegisteredFilter::NotRecorded,
        };
        let case = match row.case {
            Some(GosiCase::Active) => CaseFilter::Active,
            Some(GosiCase::Pensioner) => CaseFilter::Pensioner,
            None => CaseFilter::NotRecorded,
        };
        self.nationality_group
            .is_none_or(|group| group == row.nationality_group)
            && self.regime.is_none_or(|regime| regime == row.regime)
            && self.registered.is_none_or(|one| one == registered)
            && self.basis.is_none_or(|basis| basis == row.basis)
            && self.case.is_none_or(|one| one == case)
            && self.issue.is_none_or(|issue| row.issues.contains(&issue))
    }
}

/// The rows that match, without identity numbers. 404 for a legal entity the company does not have; 400 `q` TOO_LONG.
async fn rows(
    module: &Payroll,
    tx: &mut TenantTx,
    filter: &InsuranceFilter,
    seen: Option<&[Uuid]>,
) -> Result<Vec<InsurancePerson>, AppError> {
    let wanted = needle(filter.q.as_deref())?;
    if let Some(id) = filter.legal_entity_id {
        let known = tenancy::legal_entities::names(tx).await?;
        if !known.iter().any(|(entity, ..)| *entity == id) {
            return Err(AppError::not_found());
        }
    }
    ensure_setup(tx).await?;
    let rates = gosi::load_all(tx).await?;
    let people = listed(module, tx, filter.legal_entity_id, seen).await?;
    let ids: Vec<Uuid> = people.iter().map(|one| one.person.id).collect();
    let mut names: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|name| (name.id, name))
        .collect();
    let wages = people::payroll::pay_facts(tx, &ids, module.today()).await?;
    Ok(people
        .into_iter()
        .filter_map(|one| {
            let name = names.remove(&one.person.id)?;
            let texts = [
                name.employee_code.as_str(),
                &name.full_name_ar,
                &name.full_name_en,
            ];
            if !matches(wanted.as_deref(), texts) {
                return None;
            }
            let recorded = wages
                .get(&one.person.id)
                .and_then(|facts| facts.gosi_registered_wage);
            Some(row_of(&rates, one, name, recorded))
        })
        .filter(|row| filter.has(row))
        .collect())
}

/// Adds the masked identity numbers for a reader of every employee file. Audited.
async fn add_id_numbers(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    rows: &mut [InsurancePerson],
) -> Result<(), AppError> {
    // Without a keyring nothing can be opened.
    let Some(keyring) = module.keyring.as_deref() else {
        return Ok(());
    };
    if !holds(tx, caller, people::EMPLOYEE_READ).await? {
        return Ok(());
    }
    let ids: Vec<Uuid> = rows.iter().map(|row| row.employee.id).collect();
    let reader = (&caller.principal, meta);
    let mut numbers = people::payroll::masked_id_numbers(tx, Some(keyring), reader, &ids).await?;
    for row in rows {
        row.id_number = numbers.remove(&row.employee.id);
    }
    Ok(())
}

/// The list. Needs `payroll.run.read` (every employee) or a role in a pay group (whom that group pays); 403 without either.
/// 404 unknown `legal_entity_id`; 400 `q` TOO_LONG, `cursor` INVALID_VALUE (the list changed: begin again).
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &InsuranceFilter,
    page: &PageRequest,
) -> Result<InsurancePersonPage, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let seen = groups_with(&mut tx, caller, GroupRight::View).await?;
    let found = rows(module, &mut tx, filter, seen.as_deref()).await?;
    let total = i64::try_from(found.len()).unwrap_or(i64::MAX);
    let (mut items, page) = page_of(found, page, |row| row.employee.id)?;
    add_id_numbers(module, &mut tx, caller, meta, &mut items).await?;
    tx.commit().await?;
    Ok(InsurancePersonPage { total, items, page })
}

/// What the file is made of.
#[derive(Debug, Clone)]
pub struct InsuranceExport {
    pub rows: Vec<InsurancePerson>,
    /// (Arabic, English) name of each legal entity.
    pub legal_entities: HashMap<Uuid, (String, String)>,
}

/// Every row of the list for its file. Needs `payroll.run.export` beside the right to read, or a role that exports in the pay
/// group. Errors as [`list`]; 400 `legal_entity_id` TOO_MANY_ROWS above [`MAX_ROWS`]. Call [`record_export`] before the file leaves.
pub async fn export_rows(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &InsuranceFilter,
) -> Result<InsuranceExport, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let read = groups_with(&mut tx, caller, GroupRight::View).await?;
    let export = groups_with(&mut tx, caller, GroupRight::Export).await?;
    let seen = match (read, export) {
        (Some(read), Some(export)) => {
            Some(read.into_iter().filter(|id| export.contains(id)).collect())
        }
        (read, export) => read.or(export),
    };
    let mut rows = rows(module, &mut tx, filter, seen.as_deref()).await?;
    if rows.len() > MAX_ROWS {
        return Err(invalid("legal_entity_id", "TOO_MANY_ROWS"));
    }
    add_id_numbers(module, &mut tx, caller, meta, &mut rows).await?;
    let legal_entities = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .map(|(id, ar, en)| (id, (ar, en)))
        .collect();
    tx.commit().await?;
    Ok(InsuranceExport {
        rows,
        legal_entities,
    })
}

/// The audit event of a file with `row_count` employees: the filters, never the searched name.
pub async fn record_export(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &InsuranceFilter,
    row_count: usize,
) -> Result<(), AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PEOPLE_EXPORTED,
            entity_type: "payroll_insurance_people",
            entity_id: None,
            before: None,
            after: Some(json!({
                "format": "XLSX",
                "legal_entity_id": filter.legal_entity_id,
                "nationality_group": filter.nationality_group,
                "regime": filter.regime,
                "registered": filter.registered,
                "basis": filter.basis,
                "case": filter.case,
                "issue": filter.issue,
                "searched": filter.q.as_deref().is_some_and(|q| !q.trim().is_empty()),
                "row_count": row_count,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
