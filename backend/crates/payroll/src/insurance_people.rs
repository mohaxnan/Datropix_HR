//! What social insurance takes of each employee in the month his pay group runs next (T-0291 S-B): the list "employees and social
//! insurance" and the rows of its file. Nothing is written but the audit events.
//!
//! - **What the list says is what the run takes.** The month is that of the group's next run
//!   ([`crate::pay_group_members::NextMonths`]), the people and their facts come from the reader of the runs
//!   ([`people::payroll::employees_for_period`]), the law, the rates and the doubts from [`crate::gosi::in_month`], the amounts from
//!   [`crate::calc::GosiTerms::contribution`]. No rule of the insurance stands here.
//! - **Who reads it.** `payroll.run.read` for the company, or a role in a pay group for the people that group pays; the file
//!   needs `payroll.run.export`, or a role that exports. The age and the masked identity number only for a reader of every employee file
//!   (`people.employee.read`), as on the payslip; the number is audited. A month after the next run of a group only for who knows who
//!   moves ([`knows_leavers`]).
//! - **A run that was sent or approved** takes what its payslips say, so their figures stand here and not those of today's record.
//! - An employee who starts after that month is not in it, as he is not in that run.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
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
use crate::pay_group_members::{NextMonths, after, knows_leavers, page_of};
use crate::payslips::{Payslip, payslips_of};
use crate::{Payroll, ensure_setup, invalid, query_failed};

pub const PEOPLE_EXPORTED: Action = Action::new("payroll.insurance.export_people");

/// Rows in one file.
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

/// What somebody should look at in the record of today. The first five say why `basis` is ASSUMED, unless it is that of a payslip
/// (`from_payslip`).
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

/// One employee and his social insurance in the month his pay group runs next. Who changes group can have two rows: one in the next run
/// of each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InsurancePerson {
    pub employee: EmployeeRef,
    pub legal_entity_id: Uuid,
    /// The group that pays him in `month`.
    pub pay_group_id: Uuid,
    /// `YYYY-MM`: the month the row is about, the next run of that group; for who is in no next run the first month that group still
    /// owes him.
    pub month: String,
    /// The run of `month` was sent or approved: the law, the basis, the rates, the wage and the shares are those of its payslip, whatever
    /// was recorded since. `registered`, `case` and `issues` are always of today's record.
    pub from_payslip: bool,
    /// ISO 3166-1 alpha-3.
    pub nationality: String,
    pub nationality_group: NationalityGroup,
    /// National ID, else iqama, masked to its last 4. Null when none is recorded, when it cannot be read, and for a reader
    /// without people.employee.read for the whole company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub id_number: Option<String>,
    /// Whole years on the last day of `month`; null without a birth date, and for a reader without people.employee.read for the whole
    /// company.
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
    /// The rate version the shares come from; null when nothing is taken, and with `from_payslip`, which does not name it.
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
    /// How many rows match, on all pages.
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

/// The days of the month that starts on `from`.
fn days_of(from: NaiveDate) -> Result<(NaiveDate, NaiveDate), AppError> {
    let to = after(from).pred_opt().ok_or_else(AppError::internal)?;
    Ok((from, to))
}

/// Everybody employed in `month`, with his fixed monthly commission as the run of that month reads it.
async fn employed(
    tx: &mut TenantTx,
    entity: Uuid,
    (from, to): (NaiveDate, NaiveDate),
) -> Result<Vec<(PayrollEmployee, i64)>, AppError> {
    let people = people::payroll::employees_for_period(tx, entity, from, to, None).await?;
    let last_days = crate::components::last_paid_days(&people, to);
    let recurring = crate::components::recurring_on(tx, &last_days).await?;
    let with_commission = people.into_iter().map(|person| {
        let commission = gosi::commission_in(recurring.get(&person.id));
        (person, commission)
    });
    Ok(with_commission.collect())
}

/// Everybody the next runs pay, in one legal entity or all of them; only `seen` groups when given. Who changes group between two next
/// runs can be in both, and then has a row in each. He can also be in neither: then, for a reader who `knows_moves`, the first month in
/// which his group of that month still has to run.
async fn listed(
    module: &Payroll,
    tx: &mut TenantTx,
    legal_entity_id: Option<Uuid>,
    (seen, knows_moves): (Option<&[Uuid]>, bool),
) -> Result<Vec<Listed>, AppError> {
    let mut groups = crate::pay_groups::all(tx, legal_entity_id).await?;
    // No run can be opened for a group that is turned off.
    groups.retain(|group| group.active);
    let ids: Vec<Uuid> = groups.iter().map(|group| group.id).collect();
    let next = NextMonths::of(tx, &ids, module.today()).await?;
    let running: HashSet<Uuid> = ids.into_iter().collect();
    let mut months: BTreeMap<Uuid, BTreeSet<NaiveDate>> = BTreeMap::new();
    for group in &groups {
        let of = months.entry(group.legal_entity_id).or_default();
        of.insert(next.month(group.id));
    }
    let mut all = Vec::new();
    for (entity, months) in months {
        // The first and last day of whom no next run pays so far.
        let mut unpaid: HashMap<Uuid, (NaiveDate, Option<NaiveDate>)> = HashMap::new();
        let mut paid: HashSet<Uuid> = HashSet::new();
        for from in &months {
            let month = days_of(*from)?;
            let people = employed(tx, entity, month).await?;
            let ids: Vec<Uuid> = people.iter().map(|(person, _)| person.id).collect();
            let places = crate::pay_groups::employee_groups_at(tx, entity, *from, &ids).await?;
            for (person, commission) in people {
                let group = places.get(&person.id).filter(|id| running.contains(*id));
                match group.filter(|group| next.month(**group) == *from) {
                    Some(group) => {
                        paid.insert(person.id);
                        all.push(Listed {
                            person,
                            group: *group,
                            month,
                            commission,
                        });
                    }
                    None => {
                        unpaid.insert(person.id, (person.hire_date, person.end_date));
                    }
                }
            }
        }
        unpaid.retain(|id, _| !paid.contains(id));
        if !knows_moves {
            continue;
        }
        let (Some(first), Some(last)) = (months.first(), months.last()) else {
            continue;
        };
        let mut from = *first;
        while from <= *last && !unpaid.is_empty() {
            let month = days_of(from)?;
            let ids: Vec<Uuid> = unpaid
                .iter()
                .filter(|(_, (hired, end))| {
                    *hired <= month.1 && end.is_none_or(|end| end >= month.0)
                })
                .map(|(id, _)| *id)
                .collect();
            let mut places = crate::pay_groups::employee_groups_at(tx, entity, from, &ids).await?;
            places.retain(|_, group| running.contains(group) && next.month(*group) < from);
            if !places.is_empty() {
                for (person, commission) in employed(tx, entity, month).await? {
                    let Some(group) = places.get(&person.id) else {
                        continue;
                    };
                    unpaid.remove(&person.id);
                    all.push(Listed {
                        person,
                        group: *group,
                        month,
                        commission,
                    });
                }
            }
            from = after(from);
        }
    }
    all.retain(|one| seen.is_none_or(|seen| seen.contains(&one.group)));
    all.sort_by_cached_key(|one| (one.person.employee_code.clone(), one.person.id, one.month));
    Ok(all)
}

/// The payslips of the next runs that were sent or approved, by group and employee: what such a run takes stands in them, whatever
/// was recorded since. A run whose pay changes meanwhile is refused at the lock and calculated again.
async fn sent_payslips(
    tx: &mut TenantTx,
    people: &[Listed],
) -> Result<HashMap<(Uuid, Uuid), Payslip>, AppError> {
    let months: BTreeSet<(Uuid, NaiveDate)> =
        people.iter().map(|one| (one.group, one.month.0)).collect();
    let (groups, starts): (Vec<Uuid>, Vec<NaiveDate>) = months.into_iter().unzip();
    let runs: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT r.pay_group_id, r.id FROM payroll_runs r \
         JOIN unnest($2::uuid[], $3::date[]) AS n(pay_group_id, period_start) \
           ON n.pay_group_id = r.pay_group_id AND n.period_start = r.period_start \
         WHERE r.tenant_id = $1 AND NOT r.is_trial AND r.status IN ('REVIEWED', 'APPROVED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(groups)
    .bind(starts)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the sent runs of an insurance list"))?;
    let mut out = HashMap::new();
    for (group, run) in runs {
        for payslip in payslips_of(tx, run, None).await? {
            out.insert((group, payslip.employee_id), payslip);
        }
    }
    Ok(out)
}

/// Puts what the payslip of a sent run says in place of what today's record gives. What the record says and the remarks stay.
fn as_sent(row: &mut InsurancePerson, payslip: &Payslip) {
    let facts = &payslip.facts;
    let taken = payslip.social_insurance.as_ref();
    let rate = |code: &str| {
        let mut lines = payslip.lines.iter().filter(|line| line.code == code);
        lines.next().and_then(|line| line.rate_bp).unwrap_or(0)
    };
    let not_registered = facts.gosi_reduction == Some(GosiReduction::NotRegistered);
    let rates_bp = match taken {
        Some(_) => Some((rate("GOSI_EMPLOYEE"), rate("GOSI_EMPLOYER"))),
        None => not_registered.then_some((0, 0)),
    };
    row.from_payslip = true;
    row.regime = payslip.gosi_regime.unwrap_or(row.regime);
    row.basis = facts.gosi_basis.unwrap_or(row.basis);
    row.reduction = facts.gosi_reduction;
    row.gosi_rate_id = None;
    row.employee_rate_bp = rates_bp.map(|(employee, _)| employee);
    row.employer_rate_bp = rates_bp.map(|(_, employer)| employer);
    row.total_rate_bp = rates_bp.map(|(employee, employer)| employee + employer);
    row.branches.clone_from(&facts.gosi_branches);
    row.insurable_wage = taken.and_then(|taken| taken.insurable_wage);
    row.insurable_commission = facts.insurable_commission.map(Money::from_halalas);
    row.employee_share = taken.map(|taken| taken.employee_share);
    row.employer_share = taken.map(|taken| taken.employer_share);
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
        from_payslip: false,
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

/// The rows that match, without identity numbers; `of` as in [`listed`]. 404 for a legal entity the company does not have; 400 `q` TOO_LONG.
async fn rows(
    module: &Payroll,
    tx: &mut TenantTx,
    filter: &InsuranceFilter,
    of: (Option<&[Uuid]>, bool),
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
    let people = listed(module, tx, filter.legal_entity_id, of).await?;
    let sent = sent_payslips(tx, &people).await?;
    let ids: BTreeSet<Uuid> = people.iter().map(|one| one.person.id).collect();
    let ids: Vec<Uuid> = ids.into_iter().collect();
    let names: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|name| (name.id, name))
        .collect();
    let wages = people::payroll::pay_facts(tx, &ids, module.today()).await?;
    Ok(people
        .into_iter()
        .filter_map(|one| {
            let name = names.get(&one.person.id)?.clone();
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
            let payslip = sent.get(&(one.group, one.person.id));
            let mut row = row_of(&rates, one, name, recorded);
            if let Some(payslip) = payslip {
                as_sent(&mut row, payslip);
            }
            Some(row)
        })
        .filter(|row| filter.has(row))
        .collect())
}

/// What only a reader of every employee file gets: the masked identity numbers, audited, and the age, which everybody else loses here.
async fn personal_columns(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    rows: &mut [InsurancePerson],
) -> Result<(), AppError> {
    if !holds(tx, caller, people::EMPLOYEE_READ).await? {
        for row in rows {
            row.age = None;
        }
        return Ok(());
    }
    // Without a keyring nothing can be opened.
    let Some(keyring) = module.keyring.as_deref() else {
        return Ok(());
    };
    let ids: BTreeSet<Uuid> = rows.iter().map(|row| row.employee.id).collect();
    let ids: Vec<Uuid> = ids.into_iter().collect();
    let reader = (&caller.principal, meta);
    let numbers = people::payroll::masked_id_numbers(tx, Some(keyring), reader, &ids).await?;
    for row in rows {
        row.id_number = numbers.get(&row.employee.id).cloned();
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
    let moves = knows_leavers(&mut tx, caller).await?;
    let found = rows(module, &mut tx, filter, (seen.as_deref(), moves)).await?;
    let total = i64::try_from(found.len()).unwrap_or(i64::MAX);
    let (mut items, page) = page_of(found, page, |row| {
        format!("{}{}", row.employee.id.simple(), row.pay_group_id.simple())
    })?;
    personal_columns(module, &mut tx, caller, meta, &mut items).await?;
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
    let moves = knows_leavers(&mut tx, caller).await?;
    let mut rows = rows(module, &mut tx, filter, (seen.as_deref(), moves)).await?;
    if rows.len() > MAX_ROWS {
        return Err(invalid("legal_entity_id", "TOO_MANY_ROWS"));
    }
    personal_columns(module, &mut tx, caller, meta, &mut rows).await?;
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
