//! GOSI contribution rates as effective-dated DATA (card T-0121 D6). No global table (a global
//! table needs an ADR): the defaults ship here and are copied into each tenant's rows on first use,
//! flagged `needs_verification`. A rate change = a NEW row with its `effective_from` (rows are never
//! edited). Rows entered by a person are not flagged (that person vouches for them).
//!
//! Seeded defaults (commonly published figures, VERIFY AGAINST GOSI BEFORE PRODUCTION):
//! - Saudis insured before the 2024 social insurance law (`SAUDI_LEGACY`): annuities 9 % + 9 %,
//!   unemployment insurance (SANED) 0.75 % + 0.75 %, occupational hazards 2 % employer →
//!   employee 9.75 %, employer 11.75 %;
//! - Saudis insured under the 2024 law (`SAUDI_NEW`, from 2024-07-03): the annuities rate rises by
//!   0.5 point for each side every July from 2025 to 2028 (11 % + 11 %);
//! - non-Saudis (`NON_SAUDI`): occupational hazards 2 % employer only;
//! - contribution wage (basic + housing) between 1 500 SAR (400 SAR non-Saudi) and 45 000 SAR.
//!
//! A version can count the fixed monthly commission in that wage too ([`GosiRate::counts_commission`], T-0291 S-E), and a version that
//! changes it reaches no locked month. A ready version says nothing about it: what the company last said goes on, else the ready rates of
//! the next July would end it unseen ([`carry_commission`]).
//!
//! What a rate is made of (T-0291 S-A2, [`GosiRate::branches`]): annuities, SANED and hazards. A version entered by a person keeps
//! the split he entered, or none. A ready version is stored without one: its split is the one above ([`ready_branches`]). The split
//! shows where the money goes; every share is calculated from the two totals as before.
//!
//! The regime of an employee (T-0244 S8, knowledge/payroll-exports-and-part-time.md §2.1, D13): non-Saudi
//! nationality → `NON_SAUDI`. A Saudi is on the old law when he had contribution periods before 2024-07-03
//! ANYWHERE (Social Insurance Law decree M/273 clause Second (1)): that is the person's recorded fact
//! `gosi_prior_periods` (true → `SAUDI_LEGACY`, false → `SAUDI_NEW`). Only when it is unknown is the regime derived
//! from the hire date at this company as before (D7: on or after 2024-07-03 → `SAUDI_NEW`), which is wrong for a
//! person who contributed elsewhere before: HR records the fact on the employee's payroll details. GCC nationals →
//! hardening backlog.
//!
//! What is taken of him (T-0291, [`of_person`]) follows the facts HR recorded; nothing recorded = the usual shares:
//! - not registered at GOSI: no share of either side, for nothing is paid there for him;
//! - a Saudi pensioner who works again: only the employer's hazards share, the rate of `NON_SAUDI`, which is that branch alone.
//!   Only once he has reached the pension age of his law ([`GosiRegime::pension_age`]) on the first day of the month. Below it
//!   (an early pension), or without a birth date, what is due is an open question for counsel: the usual shares go on, and the
//!   payslip says ASSUMED.

use std::collections::BTreeSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use people::payroll::PayrollEmployee;
use people::payroll_details::GosiCase;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::calc::GosiTerms;
use crate::time_locks::busy;
use crate::{
    COMPONENT_MANAGE, Payroll, RUN_READ, conflict, ensure_setup, field_error, query_failed,
};

pub const GOSI_RATE_CREATED: Action = Action::new("payroll.gosi_rate.create");

/// The first day of the 2024 social insurance law.
pub const NEW_LAW_FROM: (i32, u32, u32) = (2024, 7, 3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GosiRegime {
    SaudiLegacy,
    SaudiNew,
    NonSaudi,
}

impl GosiRegime {
    pub const fn db_value(self) -> &'static str {
        match self {
            GosiRegime::SaudiLegacy => "SAUDI_LEGACY",
            GosiRegime::SaudiNew => "SAUDI_NEW",
            GosiRegime::NonSaudi => "NON_SAUDI",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "SAUDI_LEGACY" => Some(GosiRegime::SaudiLegacy),
            "SAUDI_NEW" => Some(GosiRegime::SaudiNew),
            "NON_SAUDI" => Some(GosiRegime::NonSaudi),
            _ => None,
        }
    }

    /// The age, in whole Gregorian years, from which a pensioner who works is insured for the hazards alone: 60 under the old
    /// law, 65 under the new one. `None` = no pension of it. VERIFY WITH COUNSEL (card T-0291): an earlier day would stop a
    /// contribution that may be due.
    const fn pension_age(self) -> Option<u32> {
        match self {
            GosiRegime::SaudiLegacy => Some(60),
            GosiRegime::SaudiNew => Some(65),
            GosiRegime::NonSaudi => None,
        }
    }

    /// The regime of an employee (module docs): `prior_periods` = his recorded GOSI history before the new law
    /// (`None` = unknown, then the hire date decides).
    pub fn of(nationality: &str, hire_date: NaiveDate, prior_periods: Option<bool>) -> Self {
        let (y, m, d) = NEW_LAW_FROM;
        let new_law = NaiveDate::from_ymd_opt(y, m, d).unwrap_or(NaiveDate::MIN);
        if nationality != "SAU" {
            return GosiRegime::NonSaudi;
        }
        match prior_periods {
            Some(true) => GosiRegime::SaudiLegacy,
            Some(false) => GosiRegime::SaudiNew,
            None if hire_date >= new_law => GosiRegime::SaudiNew,
            None => GosiRegime::SaudiLegacy,
        }
    }
}

/// Do the insurance shares of a payslip rest on what HR recorded (T-0291)?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GosiBasis {
    /// He is recorded as registered or as not registered, and of a registered Saudi also which law he is under.
    Recorded,
    /// One of them is not recorded, he is a pensioner whose usual shares go on, a Saudi of pension age without a recorded case, or
    /// a citizen of another Gulf state, who is counted as every non-Saudi.
    Assumed,
}

/// What of the usual insurance shares a payslip leaves out (T-0291).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GosiReduction {
    /// Not registered at GOSI: no share.
    NotRegistered,
    /// A pensioner: only the employer's hazards share.
    HazardsOnly,
}

impl GosiReduction {
    pub(crate) const fn db_value(self) -> &'static str {
        match self {
            GosiReduction::NotRegistered => "NOT_REGISTERED",
            GosiReduction::HazardsOnly => "HAZARDS_ONLY",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        match value {
            "NOT_REGISTERED" => Some(GosiReduction::NotRegistered),
            "HAZARDS_ONLY" => Some(GosiReduction::HazardsOnly),
            _ => None,
        }
    }
}

/// What the shares of a person rest on without a record of it. Nothing = [`GosiBasis::Recorded`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Doubts {
    /// Nobody recorded whether he is registered: he counts as registered.
    pub registration: bool,
    /// A Saudi whose law follows his hire date.
    pub law: bool,
    /// A Saudi who has reached the pension age of his law, and no case is recorded.
    pub pension_age: bool,
    /// Recorded as a pensioner, and the usual shares go on.
    pub pensioner: bool,
    /// A citizen of another Gulf state, counted as every non-Saudi.
    pub gcc: bool,
}

impl Doubts {
    fn basis(self) -> GosiBasis {
        if self == Doubts::default() {
            GosiBasis::Recorded
        } else {
            GosiBasis::Assumed
        }
    }
}

/// The insurance of one person in one month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PersonInsurance {
    pub terms: Option<GosiTerms>,
    pub basis: GosiBasis,
    /// Why `basis` is ASSUMED.
    pub doubts: Doubts,
    pub reduction: Option<GosiReduction>,
}

/// The insurance of one person in the month of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InsuredMonth {
    pub regime: GosiRegime,
    pub insurance: PersonInsurance,
    /// The branches behind his shares ([`branches_of`]); empty too without a contract, when nothing is taken.
    pub branches: Vec<GosiBranchRate>,
}

/// THE reading of a person for the month `from..=to`, for the calculation of a run and for every list that says what a run will
/// take of him. `commission` = [`commission_in`] his recurring amounts of that month.
pub(crate) fn in_month(
    rates: &[GosiRate],
    person: &PayrollEmployee,
    (from, to): (NaiveDate, NaiveDate),
    commission: i64,
) -> InsuredMonth {
    let regime = GosiRegime::of(
        &person.nationality,
        person.hire_date,
        person.gosi_prior_periods,
    );
    let mut insurance = of_person(rates, regime, person, (from, to));
    // The version of his own law says it, also for a pensioner whose rate comes from another one.
    if let Some(terms) = &mut insurance.terms
        && version_on(rates, regime, to).is_some_and(|version| version.counts_commission)
    {
        terms.commission = commission;
    }
    let branches = match &person.contract {
        Some(_) => branches_of(rates, regime, &insurance, to),
        None => Vec::new(),
    };
    InsuredMonth {
        regime,
        insurance,
        branches,
    }
}

/// The fixed monthly commission among the recurring amounts of a person, as entered for him: like housing, what a formula makes of it is
/// not asked (ADR-0018, amendment 2). A commission typed into the run of one month is an addition, never here: whether and over which
/// period it counts is a question for counsel.
pub(crate) fn commission_in(recurring: Option<&Vec<(String, i64)>>) -> i64 {
    let amounts = recurring.into_iter().flatten();
    amounts
        .filter(|(code, _)| code == COMMISSION)
        .map(|(_, amount)| *amount)
        .sum::<i64>()
        .max(0)
}

/// Days of the month `from..=to` inside the employment of `person`.
pub(crate) fn employed_days(person: &PayrollEmployee, (from, to): (NaiveDate, NaiveDate)) -> i64 {
    let first = person.hire_date.max(from);
    let last = person.end_date.map_or(to, |end| end.min(to));
    ((last - first).num_days() + 1).max(0)
}

/// What `rates` and the recorded facts of `person`, who is under `regime`, give for the month `from..=to` (module docs).
pub(crate) fn of_person(
    rates: &[GosiRate],
    regime: GosiRegime,
    person: &PayrollEmployee,
    (from, to): (NaiveDate, NaiveDate),
) -> PersonInsurance {
    if person.gosi_registered == Some(false) {
        return PersonInsurance {
            terms: None,
            basis: GosiBasis::Recorded,
            doubts: Doubts::default(),
            reduction: Some(GosiReduction::NotRegistered),
        };
    }
    let usual = terms_on(rates, regime, to);
    // Only a Saudi has a pension age here.
    let of_age = regime
        .pension_age()
        .zip(person.birth_date)
        .and_then(|(age, born)| born.checked_add_months(Months::new(age * 12)))
        .is_some_and(|day| day <= from);
    let doubts = Doubts {
        registration: person.gosi_registered.is_none(),
        law: regime != GosiRegime::NonSaudi && person.gosi_prior_periods.is_none(),
        pension_age: of_age && person.gosi_case.is_none(),
        pensioner: false,
        gcc: person.is_gcc_national(),
    };
    if regime.pension_age().is_none() || person.gosi_case != Some(GosiCase::Pensioner) {
        return PersonInsurance {
            terms: usual,
            basis: doubts.basis(),
            doubts,
            reduction: None,
        };
    }
    // The hazards branch of his own version; one entered without a split does not say it, so the rate of a non-Saudi, who is insured
    // for the hazards alone, stands in for it.
    let hazards = hazards_of(rates, regime, to)
        .map(|one| (one.employee_rate_bp, one.employer_rate_bp))
        .or_else(|| terms_on(rates, GosiRegime::NonSaudi, to).map(|t| (0, t.employer_rate_bp)));
    match (usual, hazards) {
        (Some(usual), Some((employee, employer))) if of_age => PersonInsurance {
            terms: Some(GosiTerms {
                employee_rate_bp: employee,
                employer_rate_bp: employer.min(usual.employer_rate_bp),
                ..usual
            }),
            basis: doubts.basis(),
            doubts,
            reduction: Some(GosiReduction::HazardsOnly),
        },
        _ => PersonInsurance {
            terms: usual,
            basis: GosiBasis::Assumed,
            doubts: Doubts {
                pensioner: true,
                ..doubts
            },
            reduction: None,
        },
    }
}

/// The hazards branch of the version of `regime` in force on `date`; `None` when it was entered without one.
fn hazards_of(rates: &[GosiRate], regime: GosiRegime, date: NaiveDate) -> Option<GosiBranchRate> {
    let branches = version_on(rates, regime, date)?.branches.as_ref()?;
    branches
        .iter()
        .find(|one| one.branch == GosiBranch::Hazards)
        .copied()
}

/// A branch of the social insurance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GosiBranch {
    /// Pensions.
    Annuities,
    /// Unemployment insurance.
    Saned,
    /// Occupational hazards.
    Hazards,
}

/// What a rate takes for one branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GosiBranchRate {
    pub branch: GosiBranch,
    /// 0–10000 basis points.
    #[cfg_attr(feature = "openapi", schema(minimum = 0, maximum = 10000))]
    pub employee_rate_bp: i32,
    /// 0–10000 basis points.
    #[cfg_attr(feature = "openapi", schema(minimum = 0, maximum = 10000))]
    pub employer_rate_bp: i32,
}

/// The split of the ready version of `regime` from `from` (module docs); `None` when these are not its totals.
fn ready_branches(
    regime: GosiRegime,
    from: NaiveDate,
    (employee, employer): (i32, i32),
) -> Option<Vec<GosiBranchRate>> {
    const SANED: i32 = 75;
    const HAZARDS: i32 = 200;
    DEFAULTS.iter().find(|(of, (y, m, d), ee, er, ..)| {
        *of == regime
            && NaiveDate::from_ymd_opt(*y, *m, *d) == Some(from)
            && (*ee, *er) == (employee, employer)
    })?;
    let of = |branch, employee_rate_bp, employer_rate_bp| GosiBranchRate {
        branch,
        employee_rate_bp,
        employer_rate_bp,
    };
    let hazards = of(GosiBranch::Hazards, 0, HAZARDS);
    Some(match regime {
        GosiRegime::NonSaudi => vec![hazards],
        GosiRegime::SaudiLegacy | GosiRegime::SaudiNew => vec![
            of(
                GosiBranch::Annuities,
                employee - SANED,
                employer - SANED - HAZARDS,
            ),
            of(GosiBranch::Saned, SANED, SANED),
            hazards,
        ],
    })
}

/// The branches behind the shares of one person whose `insurance` was worked out for the month that ends on `to`; empty when he
/// has no share, or the version was entered without a split.
pub(crate) fn branches_of(
    rates: &[GosiRate],
    regime: GosiRegime,
    insurance: &PersonInsurance,
    to: NaiveDate,
) -> Vec<GosiBranchRate> {
    if insurance.terms.is_none() {
        return Vec::new();
    }
    if insurance.reduction == Some(GosiReduction::HazardsOnly) {
        return hazards_of(rates, regime, to).into_iter().collect();
    }
    version_on(rates, regime, to)
        .and_then(|rate| rate.branches.clone())
        .unwrap_or_default()
}

/// The rate version the shares of `insurance` come from; `None` when there is no share.
pub(crate) fn version_of(
    rates: &[GosiRate],
    regime: GosiRegime,
    insurance: &PersonInsurance,
    to: NaiveDate,
) -> Option<Uuid> {
    insurance.terms?;
    let stands_in = insurance.reduction == Some(GosiReduction::HazardsOnly)
        && hazards_of(rates, regime, to).is_none();
    let of = if stands_in {
        GosiRegime::NonSaudi
    } else {
        regime
    };
    version_on(rates, of, to).map(|rate| rate.id)
}

/// `share` by the `rates` it was counted with, adding up to it exactly: each part in whole halalas, rounded down, and the highest
/// rate, the first of equal ones, takes the rest.
pub(crate) fn split_share(share: i64, rates: &[i32]) -> Vec<i64> {
    let total: i128 = rates.iter().map(|rate| i128::from(*rate)).sum();
    let mut parts: Vec<i64> = rates
        .iter()
        .map(|rate| {
            let part = (i128::from(share) * i128::from(*rate)).checked_div(total);
            part.and_then(|part| i64::try_from(part).ok()).unwrap_or(0)
        })
        .collect();
    let rest = share - parts.iter().sum::<i64>();
    let highest = rates.iter().max().copied();
    let at = rates.iter().position(|rate| Some(*rate) == highest);
    if let Some(part) = at.and_then(|at| parts.get_mut(at)) {
        *part += rest;
    }
    parts
}

/// (regime, effective from (y, m, d), employee bp, employer bp, min wage, max wage) — halalas.
type DefaultRate = (GosiRegime, (i32, u32, u32), i32, i32, i64, i64);

const DEFAULTS: &[DefaultRate] = &[
    (
        GosiRegime::SaudiLegacy,
        (2000, 1, 1),
        975,
        1175,
        150_000,
        4_500_000,
    ),
    (
        GosiRegime::SaudiNew,
        (2024, 7, 3),
        975,
        1175,
        150_000,
        4_500_000,
    ),
    (
        GosiRegime::SaudiNew,
        (2025, 7, 1),
        1025,
        1225,
        150_000,
        4_500_000,
    ),
    (
        GosiRegime::SaudiNew,
        (2026, 7, 1),
        1075,
        1275,
        150_000,
        4_500_000,
    ),
    (
        GosiRegime::SaudiNew,
        (2027, 7, 1),
        1125,
        1325,
        150_000,
        4_500_000,
    ),
    (
        GosiRegime::SaudiNew,
        (2028, 7, 1),
        1175,
        1375,
        150_000,
        4_500_000,
    ),
    (
        GosiRegime::NonSaudi,
        (2000, 1, 1),
        0,
        200,
        40_000,
        4_500_000,
    ),
];

/// The ready allowance of a fixed monthly commission.
const COMMISSION: &str = "COMMISSION_ALLOWANCE";

const DEFAULT_NOTE: &str =
    "Commonly published rate seeded by the system: verify against GOSI before production use.";

/// Copies the default rate versions into the tenant (once; existing rows win).
pub(crate) async fn seed_defaults(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let present: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM payroll_gosi_rates WHERE tenant_id = $1)")
            .bind(tenant)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check gosi rates"))?;
    if present {
        return Ok(());
    }
    for (regime, (y, m, d), employee, employer, min, max) in DEFAULTS {
        let from = NaiveDate::from_ymd_opt(*y, *m, *d).ok_or_else(AppError::internal)?;
        sqlx::query(
            "INSERT INTO payroll_gosi_rates (tenant_id, regime, effective_from, employee_rate_bp, employer_rate_bp, \
             min_wage, max_wage, needs_verification, note) VALUES ($1, $2, $3, $4, $5, $6, $7, true, $8) \
             ON CONFLICT DO NOTHING",
        )
        .bind(tenant)
        .bind(regime.db_value())
        .bind(from)
        .bind(employee)
        .bind(employer)
        .bind(min)
        .bind(max)
        .bind(DEFAULT_NOTE)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed gosi rates"))?;
    }
    Ok(())
}

/// One rate version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GosiRate {
    pub id: Uuid,
    pub regime: GosiRegime,
    pub effective_from: CivilDate,
    /// Employee share in basis points (975 = 9.75 %).
    pub employee_rate_bp: i32,
    pub employer_rate_bp: i32,
    /// What the two rates are made of (T-0291), adding up to them; null = this version was entered without a split.
    pub branches: Option<Vec<GosiBranchRate>>,
    /// Lowest contribution wage per month (halalas).
    pub min_wage: Money,
    /// Highest contribution wage per month (halalas).
    pub max_wage: Money,
    /// The fixed monthly commission (the allowance COMMISSION_ALLOWANCE) counts in the contribution wage beside basic and housing
    /// (T-0291). A commission typed into the run of a month never counts. A ready version goes on as the version before it.
    pub counts_commission: bool,
    /// True for the seeded defaults: check them against GOSI before production use.
    pub needs_verification: bool,
    /// From this day another version of the regime holds that was entered here, with its own word on the commission (`counts_commission`),
    /// also one entered before the company could say it; null = none after this one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_entered_from: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GosiRateList {
    /// By regime, then newest version first.
    pub items: Vec<GosiRate>,
}

/// A new rate version.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GosiRateInput {
    pub regime: GosiRegime,
    pub effective_from: CivilDate,
    /// 0–10000 basis points.
    #[cfg_attr(feature = "openapi", schema(minimum = 0, maximum = 10000))]
    pub employee_rate_bp: i32,
    /// 0–10000 basis points.
    #[cfg_attr(feature = "openapi", schema(minimum = 0, maximum = 10000))]
    pub employer_rate_bp: i32,
    /// What the two rates are made of (T-0291): each branch once (DUPLICATE), at least one (REQUIRED), rates of 0–10000
    /// (OUT_OF_RANGE), both sides adding up to the two rates (SUM_MISMATCH). Left out or null: entered without a split, and a
    /// version is never edited.
    pub branches: Option<Vec<GosiBranchRate>>,
    /// Halalas, ≥ 0 and ≤ `max_wage`.
    pub min_wage: Money,
    /// Halalas, > 0.
    pub max_wage: Money,
    /// See [`GosiRate::counts_commission`]. Left out or null: as the version of this regime that holds on `effective_from` until now. A
    /// version that changes it reaches no locked month: 409 `effective_from` LOCKED_MONTH.
    pub counts_commission: Option<bool>,
    /// Up to 500 characters (the source of the figures).
    pub note: Option<String>,
}

/// Needs `payroll.run.read`.
pub async fn list(module: &Payroll, caller: &Caller<'_>) -> Result<GosiRateList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    ensure_setup(&mut tx).await?;
    let items = load_all(&mut tx).await?;
    tx.commit().await?;
    Ok(GosiRateList { items })
}

/// What is wrong with an entered split of the rates (`employee`, `employer`).
fn branches_problem(
    branches: &[GosiBranchRate],
    (employee, employer): (i32, i32),
) -> Option<&'static str> {
    if branches.is_empty() {
        return Some("REQUIRED");
    }
    let twice = branches
        .iter()
        .enumerate()
        .any(|(at, one)| branches.iter().take(at).any(|b| b.branch == one.branch));
    if twice {
        return Some("DUPLICATE");
    }
    let rate = 0..=10_000;
    if branches
        .iter()
        .any(|b| !rate.contains(&b.employee_rate_bp) || !rate.contains(&b.employer_rate_bp))
    {
        return Some("OUT_OF_RANGE");
    }
    // At most three rates of at most 10 000 each from here on.
    let sums = branches.iter().fold((0, 0), |(ee, er), b| {
        (ee + b.employee_rate_bp, er + b.employer_rate_bp)
    });
    (sums != (employee, employer)).then_some("SUM_MISMATCH")
}

/// Ready versions count the commission as the version before them does. `rates` are by regime, newest first.
fn carry_commission(rates: &mut [GosiRate]) {
    let mut before: Option<(GosiRegime, bool)> = None;
    for rate in rates.iter_mut().rev() {
        if rate.needs_verification {
            rate.counts_commission =
                before.is_some_and(|(regime, counts)| regime == rate.regime && counts);
        }
        before = Some((rate.regime, rate.counts_commission));
    }
}

fn name_next_entered(rates: &mut [GosiRate]) {
    let next: Vec<Option<NaiveDate>> = rates
        .iter()
        .map(|rate| next_entered(rates, rate.regime, rate.effective_from.as_naive()))
        .collect();
    for (rate, next) in rates.iter_mut().zip(next) {
        rate.next_entered_from = next.map(CivilDate::from_naive);
    }
}

/// The day from which another version entered by a person says after `from` whether the commission counts.
fn next_entered(rates: &[GosiRate], regime: GosiRegime, from: NaiveDate) -> Option<NaiveDate> {
    rates
        .iter()
        .filter(|rate| rate.regime == regime && !rate.needs_verification)
        .map(|rate| rate.effective_from.as_naive())
        .filter(|day| *day > from)
        .min()
}

/// 409 `effective_from` LOCKED_MONTH when a version from `from` until `next` would hold in a month that is locked. Trial runs are never
/// locked.
async fn refuse_locked_months(
    tx: &mut TenantTx,
    from: NaiveDate,
    next: Option<NaiveDate>,
) -> Result<(), AppError> {
    let last: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT max(period_end) FROM payroll_runs WHERE tenant_id = $1 AND status = 'LOCKED' \
           AND period_end >= $2 AND ($3::date IS NULL OR period_end < $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(next)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the locked months of a gosi rate"))?;
    match last {
        None => Ok(()),
        Some(day) => Err(conflict(
            &format!(
                "Payroll is locked up to {}. What counts in the contribution wage can change only after it.",
                day.format("%Y-%m")
            ),
            "effective_from",
            "LOCKED_MONTH",
        )),
    }
}

/// What a calculation or the locking of a run takes before it reads the rates, until its transaction ends: a version is entered before
/// all of it or after. It waits only for the instant a version is stored.
pub(crate) async fn hold_rates(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(hashtextextended('payroll.gosi_rates:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the gosi rates"))?;
    Ok(())
}

/// The other side of [`hold_rates`]. It never waits, for a calculation that holds the rates may need what this transaction holds: 409
/// PAYROLL_BUSY.
async fn change_rates(tx: &mut TenantTx) -> Result<(), AppError> {
    let held: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_xact_lock(hashtextextended('payroll.gosi_rates:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("hold the gosi rates for a new version"))?;
    if held { Ok(()) } else { Err(busy()) }
}

/// Marks the calculated runs, trial runs too, with a payslip of `regime` in whose month a version from `from` holds until `next`, the day
/// another entered version begins. A version of NON_SAUDI also reaches the Saudi pensioners whose own version has no split, as in
/// [`of_person`]. Called under [`change_rates`], so no calculation is between its reading and its commit. 409 PAYROLL_BUSY
/// when somebody else works on one of them.
async fn mark_runs(
    tx: &mut TenantTx,
    versions: &[GosiRate],
    regime: GosiRegime,
    (from, next): (NaiveDate, Option<NaiveDate>),
) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let found: Vec<(Uuid, NaiveDate, String)> = sqlx::query_as(
        "SELECT DISTINCT r.id, r.period_end, p.gosi_regime FROM payroll_runs r \
         JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         WHERE r.tenant_id = $1 AND r.status = 'CALCULATED' AND NOT r.needs_recalculation \
           AND r.period_end >= $2 AND ($3::date IS NULL OR r.period_end < $3) AND p.gosi_regime IS NOT NULL \
           AND (p.gosi_regime = $4 OR ($4 = 'NON_SAUDI' AND p.facts->>'gosi_reduction' = 'HAZARDS_ONLY'))",
    )
    .bind(tenant)
    .bind(from)
    .bind(next)
    .bind(regime.db_value())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the runs a gosi rate reaches"))?;
    let reached: BTreeSet<Uuid> = found
        .into_iter()
        .filter(|(_, end, own)| {
            GosiRegime::from_db(own)
                .is_some_and(|own| own == regime || hazards_of(versions, own, *end).is_none())
        })
        .map(|(run, ..)| run)
        .collect();
    let reached: Vec<Uuid> = reached.into_iter().collect();
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = ANY($2) ORDER BY id FOR UPDATE SKIP LOCKED",
    )
    .bind(tenant)
    .bind(&reached)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("hold the runs a gosi rate reaches"))?;
    if held.len() < reached.len() {
        return Err(busy());
    }
    sqlx::query(
        "UPDATE payroll_runs SET needs_recalculation = true \
         WHERE tenant_id = $1 AND id = ANY($2) AND status = 'CALCULATED'",
    )
    .bind(tenant)
    .bind(&held)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("mark the runs a gosi rate reaches"))?;
    Ok(())
}

/// Needs `payroll.component.manage`. 409 when the regime already has a version from that date, and when it changes whether the commission
/// counts in a month that is locked; 409 PAYROLL_BUSY while a run is being calculated, checked or locked. The calculated runs it reaches
/// ask for a new calculation.
/// Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &GosiRateInput,
) -> Result<GosiRate, AppError> {
    let mut problems = Vec::new();
    for (field, value) in [
        ("employee_rate_bp", input.employee_rate_bp),
        ("employer_rate_bp", input.employer_rate_bp),
    ] {
        if !(0..=10_000).contains(&value) {
            problems.push(field_error(field, "OUT_OF_RANGE"));
        }
    }
    if input.max_wage.halalas() <= 0 {
        problems.push(field_error("max_wage", "OUT_OF_RANGE"));
    }
    if input.min_wage.halalas() < 0 || input.min_wage.halalas() > input.max_wage.halalas() {
        problems.push(field_error("min_wage", "OUT_OF_RANGE"));
    }
    let mut branches = input.branches.clone();
    if let Some(branches) = &mut branches {
        let totals = (input.employee_rate_bp, input.employer_rate_bp);
        if let Some(code) = branches_problem(branches, totals) {
            problems.push(field_error("branches", code));
        }
        branches.sort_by_key(|one| one.branch);
    }
    let note = input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > 500) {
        problems.push(field_error("note", "TOO_LONG"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    change_rates(&mut tx).await?;
    let versions = load_all(&mut tx).await?;
    let from = input.effective_from.as_naive();
    let counts_now =
        version_on(&versions, input.regime, from).is_some_and(|version| version.counts_commission);
    let counts_commission = input.counts_commission.unwrap_or(counts_now);
    let next = next_entered(&versions, input.regime, from);
    if counts_commission != counts_now {
        refuse_locked_months(&mut tx, from, next).await?;
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO payroll_gosi_rates (tenant_id, regime, effective_from, employee_rate_bp, employer_rate_bp, \
         min_wage, max_wage, needs_verification, note, branches, counts_commission) VALUES ($1, $2, $3, $4, $5, $6, $7, false, $8, $9, $10) \
         ON CONFLICT (tenant_id, regime, effective_from) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.regime.db_value())
    .bind(input.effective_from.as_naive())
    .bind(input.employee_rate_bp)
    .bind(input.employer_rate_bp)
    .bind(input.min_wage.halalas())
    .bind(input.max_wage.halalas())
    .bind(note)
    .bind(branches.as_ref().map(|branches| json!(branches)))
    .bind(counts_commission)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert gosi rate"))?;
    let Some(id) = id else {
        return Err(conflict(
            "This regime already has a rate version from that date.",
            "effective_from",
            "DUPLICATE",
        ));
    };
    mark_runs(&mut tx, &versions, input.regime, (from, next)).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: GOSI_RATE_CREATED,
            entity_type: "payroll_gosi_rate",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "regime": input.regime, "effective_from": input.effective_from,
                "employee_rate_bp": input.employee_rate_bp, "employer_rate_bp": input.employer_rate_bp,
                "min_wage": input.min_wage, "max_wage": input.max_wage, "branches": branches,
                "counts_commission": counts_commission,
            })),
        },
    )
    .await?;
    let created = load_all(&mut tx)
        .await?
        .into_iter()
        .find(|rate| rate.id == id)
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// Every rate version of the tenant, by regime then newest first.
pub(crate) async fn load_all(tx: &mut TenantTx) -> Result<Vec<GosiRate>, AppError> {
    let rows = sqlx::query(
        "SELECT id, regime, effective_from, employee_rate_bp, employer_rate_bp, min_wage, max_wage, \
         needs_verification, note, created_at, branches, counts_commission FROM payroll_gosi_rates WHERE tenant_id = $1 \
         ORDER BY regime, effective_from DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list gosi rates"))?;
    rows.iter()
        .map(|row| {
            let regime: String = row.try_get("regime")?;
            let from: NaiveDate = row.try_get("effective_from")?;
            let created: DateTime<Utc> = row.try_get("created_at")?;
            let regime = GosiRegime::from_db(&regime)
                .ok_or_else(|| sqlx::Error::Decode("unknown regime".into()))?;
            let needs_verification: bool = row.try_get("needs_verification")?;
            let (employee, employer) = (
                row.try_get("employee_rate_bp")?,
                row.try_get("employer_rate_bp")?,
            );
            let branches = match row.try_get::<Option<serde_json::Value>, _>("branches")? {
                Some(kept) => Some(
                    serde_json::from_value(kept)
                        .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
                ),
                // Only a ready version is marked so.
                None if needs_verification => ready_branches(regime, from, (employee, employer)),
                None => None,
            };
            Ok(GosiRate {
                id: row.try_get("id")?,
                regime,
                effective_from: CivilDate::from_naive(from),
                employee_rate_bp: employee,
                employer_rate_bp: employer,
                branches,
                min_wage: Money::from_halalas(row.try_get("min_wage")?),
                max_wage: Money::from_halalas(row.try_get("max_wage")?),
                counts_commission: row.try_get("counts_commission")?,
                needs_verification,
                next_entered_from: None,
                note: row.try_get("note")?,
                created_at: Timestamp::from_datetime(created),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map(|mut rates| {
            carry_commission(&mut rates);
            name_next_entered(&mut rates);
            rates
        })
        .map_err(query_failed("decode gosi rate"))
}

/// The version of `regime` in force on `date` (the latest `effective_from` on or before it).
fn version_on(rates: &[GosiRate], regime: GosiRegime, date: NaiveDate) -> Option<&GosiRate> {
    rates
        .iter()
        .filter(|rate| rate.regime == regime && rate.effective_from.as_naive() <= date)
        .max_by_key(|rate| rate.effective_from.as_naive())
}

/// What the calculation needs of the version of `regime` in force on `date`.
pub fn terms_on(rates: &[GosiRate], regime: GosiRegime, date: NaiveDate) -> Option<GosiTerms> {
    version_on(rates, regime, date).map(|rate| GosiTerms {
        employee_rate_bp: rate.employee_rate_bp,
        employer_rate_bp: rate.employer_rate_bp,
        min_wage: rate.min_wage.halalas(),
        max_wage: rate.max_wage.halalas(),
        commission: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn defaults() -> Vec<GosiRate> {
        DEFAULTS
            .iter()
            .map(
                |(regime, (y, m, d), employee, employer, min, max)| GosiRate {
                    id: Uuid::nil(),
                    regime: *regime,
                    effective_from: CivilDate::from_naive(date(*y, *m, *d)),
                    employee_rate_bp: *employee,
                    employer_rate_bp: *employer,
                    branches: ready_branches(*regime, date(*y, *m, *d), (*employee, *employer)),
                    min_wage: Money::from_halalas(*min),
                    max_wage: Money::from_halalas(*max),
                    counts_commission: false,
                    needs_verification: true,
                    next_entered_from: None,
                    note: None,
                    created_at: Timestamp::from_datetime(DateTime::<Utc>::UNIX_EPOCH),
                },
            )
            .collect()
    }

    #[test]
    fn without_a_recorded_history_the_regime_is_derived_from_nationality_and_hire_date() {
        assert_eq!(
            GosiRegime::of("EGY", date(2020, 1, 1), None),
            GosiRegime::NonSaudi
        );
        assert_eq!(
            GosiRegime::of("SAU", date(2024, 7, 2), None),
            GosiRegime::SaudiLegacy
        );
        assert_eq!(
            GosiRegime::of("SAU", date(2024, 7, 3), None),
            GosiRegime::SaudiNew
        );
    }

    #[test]
    fn the_persons_history_anywhere_decides_not_the_hire_date_here() {
        // Hired by this company in 2025 after contributing elsewhere before July 2024: old law (decree M/273
        // clause Second (1)), whatever the hire date says.
        assert_eq!(
            GosiRegime::of("SAU", date(2025, 3, 1), Some(true)),
            GosiRegime::SaudiLegacy
        );
        // A first job after the new law: new law.
        assert_eq!(
            GosiRegime::of("SAU", date(2025, 3, 1), Some(false)),
            GosiRegime::SaudiNew
        );
        // Recorded as never contributed although hired before: the record wins.
        assert_eq!(
            GosiRegime::of("SAU", date(2023, 1, 1), Some(false)),
            GosiRegime::SaudiNew
        );
        // A non-Saudi is never on either Saudi regime.
        assert_eq!(
            GosiRegime::of("EGY", date(2025, 3, 1), Some(true)),
            GosiRegime::NonSaudi
        );
        // December 2026 rates of the 2025 hire with a prior history: 9.75 % / 11.75 %, not 10.75 % / 12.75 %.
        let rates = defaults();
        let regime = GosiRegime::of("SAU", date(2025, 3, 1), Some(true));
        let terms = terms_on(&rates, regime, date(2026, 12, 31)).unwrap();
        let derived = terms_on(
            &rates,
            GosiRegime::of("SAU", date(2025, 3, 1), None),
            date(2026, 12, 31),
        )
        .unwrap();
        assert_eq!(
            (terms.employee_rate_bp, terms.employer_rate_bp),
            (975, 1175)
        );
        assert_eq!(
            (derived.employee_rate_bp, derived.employer_rate_bp),
            (1075, 1275)
        );
    }

    /// A Saudi hired in 2020, nothing recorded.
    fn person() -> PayrollEmployee {
        PayrollEmployee {
            id: Uuid::nil(),
            employee_code: "E1".into(),
            nationality: "SAU".into(),
            hire_date: date(2020, 1, 1),
            end_date: None,
            legal_entity_id: Uuid::nil(),
            contract_end: None,
            contract: None,
            gosi_prior_periods: None,
            gosi_registered: None,
            gosi_case: None,
            birth_date: None,
        }
    }

    /// January 2027 of `person`.
    fn insured(person: &PayrollEmployee) -> PersonInsurance {
        let prior = person.gosi_prior_periods;
        let regime = GosiRegime::of(&person.nationality, person.hire_date, prior);
        let month = (date(2027, 1, 1), date(2027, 1, 31));
        of_person(&defaults(), regime, person, month)
    }

    fn shares(insurance: PersonInsurance) -> Option<(i32, i32)> {
        let terms = insurance.terms;
        terms.map(|terms| (terms.employee_rate_bp, terms.employer_rate_bp))
    }

    /// T-0291: whatever is not recorded, the shares are those of the release before, for every regime.
    #[test]
    fn without_a_recorded_fact_the_shares_are_the_usual_ones() {
        for (nationality, prior) in [
            ("SAU", None),
            ("SAU", Some(true)),
            ("SAU", Some(false)),
            ("EGY", None),
        ] {
            let one = PayrollEmployee {
                nationality: nationality.into(),
                gosi_prior_periods: prior,
                // Old enough for any pension: age alone changes nothing.
                birth_date: Some(date(1950, 1, 1)),
                ..person()
            };
            let regime = GosiRegime::of(nationality, one.hire_date, prior);
            let now = insured(&one);
            assert_eq!(
                now.terms,
                terms_on(&defaults(), regime, date(2027, 1, 31)),
                "{nationality} {prior:?}"
            );
            assert_eq!((now.basis, now.reduction), (GosiBasis::Assumed, None));
        }
    }

    #[test]
    fn who_is_not_registered_has_no_share_and_who_is_has_the_usual_ones() {
        let registered = |gosi_registered, gosi_prior_periods, nationality: &str| PayrollEmployee {
            gosi_registered,
            gosi_prior_periods,
            nationality: nationality.into(),
            ..person()
        };
        for nationality in ["SAU", "EGY"] {
            let none = insured(&registered(Some(false), None, nationality));
            assert_eq!(none.terms, None);
            assert_eq!(none.basis, GosiBasis::Recorded);
            assert_eq!(none.reduction, Some(GosiReduction::NotRegistered));
        }
        let old_law = insured(&registered(Some(true), Some(true), "SAU"));
        assert_eq!(shares(old_law), Some((975, 1175)));
        assert_eq!(old_law.basis, GosiBasis::Recorded);
        // Registered, but which law he is under is only derived.
        let derived = insured(&registered(Some(true), None, "SAU"));
        assert_eq!(shares(derived), Some((975, 1175)));
        assert_eq!(derived.basis, GosiBasis::Assumed);
        let foreigner = insured(&registered(Some(true), None, "EGY"));
        assert_eq!(shares(foreigner), Some((0, 200)));
        assert_eq!(foreigner.basis, GosiBasis::Recorded);
        // q1064-6: that a citizen of another Gulf state is counted as every non-Saudi is our own assumption.
        let gulf = insured(&registered(Some(true), None, "KWT"));
        assert_eq!(shares(gulf), Some((0, 200)));
        assert_eq!(gulf.basis, GosiBasis::Assumed);
    }

    #[test]
    fn a_pensioner_of_age_costs_the_hazards_share_of_the_employer_alone() {
        let pensioner = |prior, birth_date| PayrollEmployee {
            gosi_registered: Some(true),
            gosi_prior_periods: Some(prior),
            gosi_case: Some(GosiCase::Pensioner),
            birth_date,
            ..person()
        };
        // 60 on the first day of the month under the old law, 65 under the new one.
        for (prior, born) in [(true, date(1967, 1, 1)), (false, date(1962, 1, 1))] {
            let of_age = insured(&pensioner(prior, Some(born)));
            assert_eq!(shares(of_age), Some((0, 200)));
            assert_eq!(of_age.reduction, Some(GosiReduction::HazardsOnly));
            assert_eq!(of_age.basis, GosiBasis::Recorded);
            // The bounds of the wage stay those of a Saudi.
            assert_eq!(of_age.terms.map(|t| t.min_wage), Some(150_000));
        }
        // A day too young, or nobody knows: the usual shares go on.
        for (prior, born, usual) in [
            (true, Some(date(1967, 1, 2)), (975, 1175)),
            (false, Some(date(1962, 1, 2)), (1075, 1275)),
            (true, None, (975, 1175)),
        ] {
            let open = insured(&pensioner(prior, born));
            assert_eq!(shares(open), Some(usual));
            assert_eq!((open.basis, open.reduction), (GosiBasis::Assumed, None));
        }
        // q1064-7: of age, and nobody recorded whether he draws a pension.
        let silent = |born| PayrollEmployee {
            gosi_case: None,
            ..pensioner(true, Some(born))
        };
        let of_age = insured(&silent(date(1967, 1, 1)));
        assert_eq!(shares(of_age), Some((975, 1175)));
        assert_eq!(of_age.basis, GosiBasis::Assumed);
        let younger = insured(&silent(date(1967, 1, 2)));
        assert_eq!(younger.basis, GosiBasis::Recorded);
        // A contributor of any age pays like everybody.
        let active = PayrollEmployee {
            gosi_case: Some(GosiCase::Active),
            ..pensioner(true, Some(date(1950, 1, 1)))
        };
        assert_eq!(shares(insured(&active)), Some((975, 1175)));
        // The case of somebody who is no Saudi any more changes nothing.
        let foreigner = PayrollEmployee {
            nationality: "EGY".into(),
            ..pensioner(true, Some(date(1950, 1, 1)))
        };
        assert_eq!(shares(insured(&foreigner)), Some((0, 200)));
        assert_eq!(insured(&foreigner).reduction, None);
    }

    fn of(branch: GosiBranch, employee_rate_bp: i32, employer_rate_bp: i32) -> GosiBranchRate {
        GosiBranchRate {
            branch,
            employee_rate_bp,
            employer_rate_bp,
        }
    }

    /// T-0291 S-A2: each ready version has its split, both sides add up, and the annuities are the same for both.
    #[test]
    fn every_ready_version_is_split_and_adds_up() {
        for rate in defaults() {
            let branches = rate.branches.expect("a ready version has a split");
            let totals = (rate.employee_rate_bp, rate.employer_rate_bp);
            assert_eq!(branches_problem(&branches, totals), None, "{totals:?}");
            match branches.as_slice() {
                [hazards] => assert_eq!(*hazards, of(GosiBranch::Hazards, 0, 200)),
                [annuities, saned, hazards] => {
                    assert_eq!(annuities.branch, GosiBranch::Annuities);
                    assert_eq!(annuities.employee_rate_bp, annuities.employer_rate_bp);
                    assert!((900..=1_100).contains(&annuities.employee_rate_bp));
                    assert_eq!(*saned, of(GosiBranch::Saned, 75, 75));
                    assert_eq!(*hazards, of(GosiBranch::Hazards, 0, 200));
                }
                other => panic!("{other:?}"),
            }
        }
        // Other totals, or another day, are no ready version: nobody guesses their split.
        let legacy = GosiRegime::SaudiLegacy;
        assert_eq!(ready_branches(legacy, date(2000, 1, 1), (900, 1_100)), None);
        assert_eq!(ready_branches(legacy, date(2001, 1, 1), (975, 1_175)), None);
    }

    #[test]
    fn a_split_that_does_not_fit_is_named() {
        use GosiBranch::{Annuities, Hazards, Saned};
        let totals = (975, 1_175);
        let right = [
            of(Annuities, 900, 900),
            of(Saned, 75, 75),
            of(Hazards, 0, 200),
        ];
        assert_eq!(branches_problem(&right, totals), None);
        assert_eq!(branches_problem(&[], totals), Some("REQUIRED"));
        let twice = [of(Annuities, 900, 1_100), of(Annuities, 75, 75)];
        assert_eq!(branches_problem(&twice, totals), Some("DUPLICATE"));
        let below = [of(Annuities, 1_050, 1_250), of(Saned, -75, -75)];
        assert_eq!(branches_problem(&below, totals), Some("OUT_OF_RANGE"));
        let over = [of(Annuities, i32::MAX, 0), of(Saned, i32::MAX, 0)];
        assert_eq!(branches_problem(&over, totals), Some("OUT_OF_RANGE"));
        // The sides are summed each for itself.
        let moved = [of(Annuities, 1_000, 875), of(Hazards, 0, 275)];
        assert_eq!(branches_problem(&moved, totals), Some("SUM_MISMATCH"));
    }

    #[test]
    fn a_share_is_split_to_the_halala() {
        // 9.75 % of 1 500.05: 146.25 = 135.00 + 11.25; the rest goes to the annuities.
        assert_eq!(split_share(14_625, &[900, 75, 0]), [13_500, 1_125, 0]);
        assert_eq!(split_share(100, &[900, 75, 200]), [77, 6, 17]);
        // The highest rate takes the rest wherever it stands, the first of equal ones.
        assert_eq!(split_share(10, &[1, 2]), [3, 7]);
        assert_eq!(split_share(5, &[1, 1]), [3, 2]);
        assert_eq!(split_share(12_000, &[200]), [12_000]);
        assert_eq!(split_share(0, &[0, 0]), [0, 0]);
        assert_eq!(split_share(7, &[]), Vec::<i64>::new());
        for share in 0..2_000 {
            for rates in [[900, 75, 200], [1_100, 75, 200], [1, 1, 1], [0, 0, 200]] {
                let parts = split_share(share, &rates);
                assert_eq!(parts.iter().sum::<i64>(), share);
                assert!(parts.iter().all(|part| *part >= 0), "{share} {rates:?}");
            }
        }
    }

    #[test]
    fn the_branches_of_a_person_are_those_of_his_shares() {
        let month_end = date(2027, 1, 31);
        let of_one = |person: &PayrollEmployee, rates: &[GosiRate]| {
            let prior = person.gosi_prior_periods;
            let regime = GosiRegime::of(&person.nationality, person.hire_date, prior);
            let insurance = of_person(rates, regime, person, (date(2027, 1, 1), month_end));
            branches_of(rates, regime, &insurance, month_end)
        };
        let saudi = person();
        assert_eq!(of_one(&saudi, &defaults()).len(), 3);
        let free = PayrollEmployee {
            gosi_registered: Some(false),
            ..person()
        };
        assert_eq!(of_one(&free, &defaults()), []);
        let pensioner = PayrollEmployee {
            gosi_case: Some(GosiCase::Pensioner),
            birth_date: Some(date(1950, 1, 1)),
            ..person()
        };
        assert_eq!(
            of_one(&pensioner, &defaults()),
            [of(GosiBranch::Hazards, 0, 200)]
        );
        // q1078-7: with a split of its own the version decides, whatever a non-Saudi pays.
        let mut rates = defaults();
        for rate in &mut rates {
            if rate.regime == GosiRegime::NonSaudi {
                rate.employer_rate_bp = 250;
                rate.branches = Some(vec![of(GosiBranch::Hazards, 0, 250)]);
            }
        }
        assert_eq!(
            of_one(&pensioner, &rates),
            [of(GosiBranch::Hazards, 0, 200)]
        );
        // A version entered without a split says nothing.
        for rate in &mut rates {
            rate.branches = None;
        }
        assert_eq!(of_one(&saudi, &rates), []);
        assert_eq!(of_one(&pensioner, &rates), []);
        let month = (date(2027, 1, 1), month_end);
        let shares = of_person(&rates, GosiRegime::SaudiLegacy, &pensioner, month).terms;
        let shares = shares.map(|t| (t.employee_rate_bp, t.employer_rate_bp));
        assert_eq!(shares, Some((0, 250)));
    }

    #[test]
    fn the_version_in_force_is_picked_by_date() {
        let rates = defaults();
        let legacy = terms_on(&rates, GosiRegime::SaudiLegacy, date(2026, 12, 31)).unwrap();
        assert_eq!(
            (legacy.employee_rate_bp, legacy.employer_rate_bp),
            (975, 1175)
        );
        let new_2026_june = terms_on(&rates, GosiRegime::SaudiNew, date(2026, 6, 30)).unwrap();
        assert_eq!(new_2026_june.employee_rate_bp, 1025);
        let new_2026_july = terms_on(&rates, GosiRegime::SaudiNew, date(2026, 7, 31)).unwrap();
        assert_eq!(new_2026_july.employee_rate_bp, 1075);
        assert_eq!(new_2026_july.employer_rate_bp, 1275);
        let foreign = terms_on(&rates, GosiRegime::NonSaudi, date(2026, 7, 31)).unwrap();
        assert_eq!(
            (foreign.employee_rate_bp, foreign.employer_rate_bp),
            (0, 200)
        );
        assert!(terms_on(&rates, GosiRegime::SaudiNew, date(2024, 1, 31)).is_none());
    }

    /// A company counts the commission from February 2027 on: the ready rates of July 2027 and 2028 change the rates and not that, until
    /// the company itself says no. The other laws are not touched.
    #[test]
    fn a_ready_version_does_not_end_the_commission() {
        let entered = |from: NaiveDate, counts| GosiRate {
            effective_from: CivilDate::from_naive(from),
            counts_commission: counts,
            needs_verification: false,
            regime: GosiRegime::SaudiNew,
            ..defaults().remove(0)
        };
        let mut rates = defaults();
        rates.push(entered(date(2027, 2, 1), true));
        rates.push(entered(date(2028, 9, 1), false));
        // As the query answers them.
        rates.sort_by_key(|rate| {
            let day = rate.effective_from.as_naive();
            (rate.regime.db_value(), std::cmp::Reverse(day))
        });
        carry_commission(&mut rates);
        name_next_entered(&mut rates);
        let counts = |regime, y, m| {
            let version = version_on(&rates, regime, date(y, m, 28)).unwrap();
            version.counts_commission
        };
        let new = GosiRegime::SaudiNew;
        let found = [
            counts(new, 2027, 1),
            counts(new, 2027, 2),
            counts(new, 2027, 7),
            counts(new, 2028, 8),
            counts(new, 2028, 9),
            counts(GosiRegime::SaudiLegacy, 2027, 7),
            counts(GosiRegime::NonSaudi, 2027, 7),
        ];
        assert_eq!(found, [false, true, true, true, false, false, false]);
        assert_eq!(
            next_entered(&rates, new, date(2027, 2, 1)),
            Some(date(2028, 9, 1))
        );
        let named = |regime, y, m| {
            let version = version_on(&rates, regime, date(y, m, 28)).unwrap();
            version.next_entered_from.map(|date| date.as_naive())
        };
        assert_eq!(named(new, 2027, 1), Some(date(2027, 2, 1)));
        assert_eq!(named(new, 2027, 2), Some(date(2028, 9, 1)));
        assert_eq!(named(new, 2028, 9), None);
        assert_eq!(named(GosiRegime::NonSaudi, 2027, 1), None);
    }

    #[test]
    fn only_the_fixed_commission_is_a_commission_of_the_wage() {
        let recurring = vec![
            ("TRANSPORT".to_owned(), 60_000),
            (COMMISSION.to_owned(), 150_000),
            ("COMMISSION".to_owned(), 99),
        ];
        assert_eq!(commission_in(Some(&recurring)), 150_000);
        assert_eq!(commission_in(None), 0);
    }
}
