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
    /// One of them is not recorded, or he is a pensioner whose usual shares go on.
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

/// The insurance of one person in one month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PersonInsurance {
    pub terms: Option<GosiTerms>,
    pub basis: GosiBasis,
    pub reduction: Option<GosiReduction>,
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
            reduction: Some(GosiReduction::NotRegistered),
        };
    }
    let usual = terms_on(rates, regime, to);
    let law_known = regime == GosiRegime::NonSaudi || person.gosi_prior_periods.is_some();
    let basis = if person.gosi_registered.is_some() && law_known {
        GosiBasis::Recorded
    } else {
        GosiBasis::Assumed
    };
    let pension_age = regime.pension_age();
    let Some(age) = pension_age.filter(|_| person.gosi_case == Some(GosiCase::Pensioner)) else {
        return PersonInsurance {
            terms: usual,
            basis,
            reduction: None,
        };
    };
    let of_age = person
        .birth_date
        .and_then(|born| born.checked_add_months(Months::new(age * 12)))
        .is_some_and(|day| day <= from);
    let hazards = terms_on(rates, GosiRegime::NonSaudi, to);
    match (usual, hazards) {
        (Some(usual), Some(hazards)) if of_age => PersonInsurance {
            terms: Some(GosiTerms {
                employee_rate_bp: 0,
                employer_rate_bp: hazards.employer_rate_bp.min(usual.employer_rate_bp),
                ..usual
            }),
            basis,
            reduction: Some(GosiReduction::HazardsOnly),
        },
        _ => PersonInsurance {
            terms: usual,
            basis: GosiBasis::Assumed,
            reduction: None,
        },
    }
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
    /// Lowest contribution wage per month (halalas).
    pub min_wage: Money,
    /// Highest contribution wage per month (halalas).
    pub max_wage: Money,
    /// True for the seeded defaults: check them against GOSI before production use.
    pub needs_verification: bool,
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
    /// Halalas, ≥ 0 and ≤ `max_wage`.
    pub min_wage: Money,
    /// Halalas, > 0.
    pub max_wage: Money,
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

/// Needs `payroll.component.manage`. 409 when the regime already has a version from that date.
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
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO payroll_gosi_rates (tenant_id, regime, effective_from, employee_rate_bp, employer_rate_bp, \
         min_wage, max_wage, needs_verification, note) VALUES ($1, $2, $3, $4, $5, $6, $7, false, $8) \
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
                "min_wage": input.min_wage, "max_wage": input.max_wage,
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
         needs_verification, note, created_at FROM payroll_gosi_rates WHERE tenant_id = $1 \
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
            Ok(GosiRate {
                id: row.try_get("id")?,
                regime: GosiRegime::from_db(&regime)
                    .ok_or_else(|| sqlx::Error::Decode("unknown regime".into()))?,
                effective_from: CivilDate::from_naive(from),
                employee_rate_bp: row.try_get("employee_rate_bp")?,
                employer_rate_bp: row.try_get("employer_rate_bp")?,
                min_wage: Money::from_halalas(row.try_get("min_wage")?),
                max_wage: Money::from_halalas(row.try_get("max_wage")?),
                needs_verification: row.try_get("needs_verification")?,
                note: row.try_get("note")?,
                created_at: Timestamp::from_datetime(created),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode gosi rate"))
}

/// The version of `regime` in force on `date` (the latest `effective_from` on or before it).
pub fn terms_on(rates: &[GosiRate], regime: GosiRegime, date: NaiveDate) -> Option<GosiTerms> {
    rates
        .iter()
        .filter(|rate| rate.regime == regime && rate.effective_from.as_naive() <= date)
        .max_by_key(|rate| rate.effective_from.as_naive())
        .map(|rate| GosiTerms {
            employee_rate_bp: rate.employee_rate_bp,
            employer_rate_bp: rate.employer_rate_bp,
            min_wage: rate.min_wage.halalas(),
            max_wage: rate.max_wage.halalas(),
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
                    min_wage: Money::from_halalas(*min),
                    max_wage: Money::from_halalas(*max),
                    needs_verification: true,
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
}
