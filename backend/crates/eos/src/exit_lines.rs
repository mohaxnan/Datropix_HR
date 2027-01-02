//! The money an exit adds to the settlement (card T-0152 slice 2; rules R2, R5; Labour Law Arts. 2,
//! 76, 77), pure, and what the settlement reads of its exit case.
//!
//! - **Notice not kept (Art. 76, R-NT-03).** The missing days × a day of the monthly wage. Owed by
//!   the employer it is the line `NOTICE_PAY`; owed by the worker it is the line `NOTICE_OWED`, which
//!   is deducted only after HR confirmed the set-off on the settlement (Q-E1,
//!   [`crate::exit_rules::NOTICE_DEBT_NEEDS_HR_CONFIRMATION`]).
//! - **Termination without a valid reason (Art. 77).** The amount the contract fixes when HR typed
//!   one; else 15 days' wage for each year of service (indefinite contract) or the wage of the rest of
//!   the term (fixed term), and never less than two months' wage. The line `ART_77_COMPENSATION`.
//!
//! The wage of both is the actual wage (Art. 2: basic + housing + the other regular allowances), a
//! day is 1/30 of it (`knowledge/saudi-labor-rules.md` C2). Every value the law leaves open is a
//! named constant here or in [`crate::exit_rules`]; the tests name the behaviour that moves with it.

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::exit_rules::{
    self, CONSENT_RELEASES_EMPLOYEE_NOTICE, ExitInitiatedBy, ExitLegalReason, ExitNoticeSide,
    ExitTerms,
};
use crate::query_failed;
use crate::rules::{WageComponent, mul_div};
use crate::settlements::service_period;

/// The wage of the notice and Art. 77 lines: the actual wage (Arts. 2, 76, 77), with the recurring allowances beyond the
/// contract that [`crate::rules::ContractWage::of`] always counts.
pub const EXIT_WAGE_COMPONENTS: [WageComponent; 3] = [
    WageComponent::Basic,
    WageComponent::Housing,
    WageComponent::Other,
];
/// A month of wage is 30 days (Art. 2; convention C2).
pub const WAGE_DAYS_PER_MONTH: i64 = 30;
/// Art. 77(1): days of wage for each year of service under an indefinite contract.
pub const ART77_DAYS_PER_YEAR: i64 = 15;
/// Art. 77(3): the compensation of (1) and (2) is never less than this many months of wage.
pub const ART77_MINIMUM_MONTHS: i64 = 2;
/// Q18 (open): the employer ended it without a valid reason AND without the notice. Product
/// reading: both the Art. 76 and the Art. 77 line appear, the settlement warns
/// (`NOTICE_AND_COMPENSATION_BOTH`) and is sent only after HR confirmed it.
pub const NOTICE_AND_COMPENSATION_NEED_HR_CONFIRMATION: bool = true;
/// The largest amount HR may type as the contract's compensation (halalas).
pub const MAX_CONTRACT_COMPENSATION: i64 = 100_000_000_000;

/// How the Art. 77 line was reached (its `rate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompensationBasis {
    /// The amount the contract fixes, typed by HR.
    ContractAmount,
    /// Art. 77(1): 15 days' wage per year of service, partial years pro rata by days.
    YearsOfService,
    /// Art. 77(2): the wage of the rest of a fixed term.
    RemainingTerm,
    /// Art. 77(3): two months' wage, because (1) or (2) gave less.
    Minimum,
    /// The formula of his pay group, which gives more than the law (T-0290 S-B).
    GroupFormula,
}

impl CompensationBasis {
    pub const fn code(self) -> &'static str {
        match self {
            CompensationBasis::ContractAmount => "CONTRACT_AMOUNT",
            CompensationBasis::YearsOfService => "15_DAYS_PER_YEAR",
            CompensationBasis::RemainingTerm => "REMAINING_TERM",
            CompensationBasis::Minimum => "MINIMUM_2_MONTHS",
            CompensationBasis::GroupFormula => "GROUP_FORMULA",
        }
    }
}

/// The contract the compensation is computed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompensationTerm {
    /// Indefinite: the days of service and the days of a service year (the rules' `days_per_year`).
    Indefinite {
        service_days: i64,
        days_per_year: i64,
    },
    /// Fixed term: the days left after the last working day, months counted as 30 days
    /// ([`remaining_term_days`]).
    Fixed { remaining_days: i64 },
}

/// The Art. 77 line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compensation {
    pub amount: i64,
    pub basis: CompensationBasis,
    /// The days the amount was calculated from: days of service (15 days' wage per year of them),
    /// days left of the term, 60 for the minimum; none for a contract amount.
    pub days: Option<i64>,
}

/// Art. 76: the wage of `shortfall_days` missing notice days (halalas; a day = wage / 30).
pub fn notice_amount(monthly_wage: i64, shortfall_days: i32) -> i64 {
    mul_div(
        i128::from(monthly_wage.max(0)),
        i128::from(shortfall_days.max(0)),
        i128::from(WAGE_DAYS_PER_MONTH),
    )
}

/// The days left of a fixed term after `last_working_day`, up to and including `contract_end`:
/// whole calendar months count as 30 days each, the rest as days (0 when the term is over).
pub fn remaining_term_days(last_working_day: NaiveDate, contract_end: NaiveDate) -> i64 {
    let Some(first_unworked) = last_working_day.succ_opt() else {
        return 0;
    };
    let left = service_period(first_unworked, contract_end);
    (i64::from(left.years) * 12 + i64::from(left.months)) * WAGE_DAYS_PER_MONTH
        + i64::from(left.days)
}

/// Art. 77: the compensation for a termination without a valid reason. `contract_amount` (typed by
/// HR) stands as it is; else the law's amount, at least two months' wage.
pub fn compensation(
    monthly_wage: i64,
    term: CompensationTerm,
    contract_amount: Option<i64>,
) -> Compensation {
    if let Some(amount) = contract_amount {
        return Compensation {
            amount: amount.max(0),
            basis: CompensationBasis::ContractAmount,
            days: None,
        };
    }
    let wage = i128::from(monthly_wage.max(0));
    let (by_law, basis, days) = match term {
        CompensationTerm::Indefinite {
            service_days,
            days_per_year,
        } => {
            let days = service_days.max(0);
            let amount = mul_div(
                wage,
                i128::from(ART77_DAYS_PER_YEAR) * i128::from(days),
                i128::from(WAGE_DAYS_PER_MONTH) * i128::from(days_per_year),
            );
            (amount, CompensationBasis::YearsOfService, days)
        }
        CompensationTerm::Fixed { remaining_days } => {
            let days = remaining_days.max(0);
            let amount = mul_div(wage, i128::from(days), i128::from(WAGE_DAYS_PER_MONTH));
            (amount, CompensationBasis::RemainingTerm, days)
        }
    };
    let minimum = monthly_wage.max(0).saturating_mul(ART77_MINIMUM_MONTHS);
    if by_law < minimum {
        Compensation {
            amount: minimum,
            basis: CompensationBasis::Minimum,
            days: Some(ART77_MINIMUM_MONTHS * WAGE_DAYS_PER_MONTH),
        }
    } else {
        Compensation {
            amount: by_law,
            basis,
            days: Some(days),
        }
    }
}

/// What the settlement keeps of its exit case (jsonb `calculation.exit`, frozen with the amounts),
/// and what it answers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementExit {
    pub exit_case_id: Uuid,
    pub initiated_by: ExitInitiatedBy,
    /// Who owed the notice; null = none under this reason or contract.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub notice_owed_by: Option<ExitNoticeSide>,
    pub notice_required_days: i32,
    pub notice_given_days: i32,
    /// `notice_required_days − notice_given_days`, at least 0.
    pub notice_shortfall_days: i32,
    /// The worker left early with his written consent on the case: the missing days are no debt of
    /// his (Q-E5).
    pub released_by_consent: bool,
    /// The monthly wage of the notice lines (the actual wage: basic + housing + other + recurring allowances), halalas; a
    /// day is 1/30 of it.
    pub wage_base: Money,
    /// Art. 76: what the worker owes for the notice he did not keep (halalas), whether it is
    /// deducted or not: `notice_owed` is this amount once HR confirmed the set-off, else 0.
    pub notice_owed_calculated: Money,
    /// Art. 88: the last day to pay the dues (the last working day + 7 when the employer ended it,
    /// + 14 when the worker did, + 7 otherwise).
    pub due_by: CivilDate,
}

/// The exit case of a settlement, as the calculation reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExitFacts {
    pub(crate) case_id: Uuid,
    pub(crate) terms: ExitTerms,
    pub(crate) required_days: i32,
    pub(crate) given_days: i32,
}

/// The notice money of a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoticeMoney {
    pub(crate) exit: SettlementExit,
    /// Art. 76, owed to the worker (0 unless the employer owed the notice).
    pub(crate) notice_pay: i64,
}

/// The notice figures and money of a case for a settlement ending on `last_working_day` (pure).
/// The days are the ones stored on the case (what its page shows); who owed them is read from the
/// reason and the contract as it is now.
pub(crate) fn notice_money(
    facts: &ExitFacts,
    fixed_term: bool,
    monthly_wage: i64,
    last_working_day: NaiveDate,
) -> NoticeMoney {
    let owed_by = exit_rules::notice(&facts.terms, fixed_term).owed_by;
    let shortfall = (facts.required_days - facts.given_days).max(0);
    let amount = notice_amount(monthly_wage, shortfall);
    let released = owed_by == Some(ExitNoticeSide::Employee)
        && shortfall > 0
        && CONSENT_RELEASES_EMPLOYEE_NOTICE
        && facts.terms.consent_on.is_some();
    let owed = match owed_by {
        Some(ExitNoticeSide::Employee) if !released => amount,
        _ => 0,
    };
    let notice_pay = match owed_by {
        Some(ExitNoticeSide::Employer) => amount,
        _ => 0,
    };
    NoticeMoney {
        exit: SettlementExit {
            exit_case_id: facts.case_id,
            initiated_by: facts.terms.initiated_by,
            notice_owed_by: owed_by,
            notice_required_days: facts.required_days,
            notice_given_days: facts.given_days,
            notice_shortfall_days: shortfall,
            released_by_consent: released,
            wage_base: Money::from_halalas(monthly_wage.max(0)),
            notice_owed_calculated: Money::from_halalas(owed),
            due_by: CivilDate::from_naive(exit_rules::due_by(
                facts.terms.initiated_by,
                last_working_day,
            )),
        },
        notice_pay,
    }
}

/// The exit case `case_id` of this company as the settlement reads it; `None` when there is none.
/// The contract that decides an exit: the one that covers the last working day, which is also the one the wage
/// of that day comes from. The ONE read for the notice days of the exit case and for the notice money and the
/// Art. 77 compensation of the settlement, so the two cannot follow different contracts (a renewal that starts
/// after the last day decides nothing). `None` = no contract covers the day: read as indefinite, and the wage is
/// then 0 with the NO_CONTRACT warning, so no exit money follows from it.
pub(crate) async fn contract_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    last_working_day: NaiveDate,
) -> Result<Option<people::payroll::ContractTerms>, AppError> {
    people::payroll::contract_terms_on(tx, employee_id, last_working_day).await
}

pub(crate) async fn facts_of(
    tx: &mut TenantTx,
    case_id: Uuid,
) -> Result<Option<ExitFacts>, AppError> {
    let row = sqlx::query(
        "SELECT initiated_by, legal_reason, notice_date, last_working_day, notice_days, notice_required_days, \
         notice_given_days, resignation_submitted_on, deferred_until, objection_heard_on, consent_on \
         FROM exit_cases WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the exit case of a settlement"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let decoded = (|| -> Result<ExitFacts, sqlx::Error> {
        let unknown = || sqlx::Error::Decode("unknown exit case code".into());
        let reason: String = row.try_get("legal_reason")?;
        let by: String = row.try_get("initiated_by")?;
        Ok(ExitFacts {
            case_id,
            terms: ExitTerms {
                legal_reason: ExitLegalReason::from_db(&reason).ok_or_else(unknown)?,
                initiated_by: ExitInitiatedBy::from_db(&by).ok_or_else(unknown)?,
                notice_date: row.try_get("notice_date")?,
                last_working_day: row.try_get("last_working_day")?,
                notice_days: row.try_get("notice_days")?,
                resignation_submitted_on: row.try_get("resignation_submitted_on")?,
                deferred_until: row.try_get("deferred_until")?,
                // Free texts and the Art. 87 case move no money: not read.
                deferral_reason: None,
                objection_heard_on: row.try_get("objection_heard_on")?,
                consent_on: row.try_get("consent_on")?,
                art87_case: None,
                art87_date: None,
            },
            required_days: row.try_get("notice_required_days")?,
            given_days: row.try_get("notice_given_days")?,
        })
    })();
    decoded
        .map(Some)
        .map_err(query_failed("decode the exit case of a settlement"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn facts(reason: ExitLegalReason, by: ExitInitiatedBy, required: i32, given: i32) -> ExitFacts {
        ExitFacts {
            case_id: Uuid::from_u128(7),
            terms: ExitTerms {
                legal_reason: reason,
                initiated_by: by,
                notice_date: date(2026, 11, 1),
                last_working_day: date(2026, 11, 1) + chrono::Duration::days(i64::from(given)),
                notice_days: None,
                resignation_submitted_on: reason.is_resignation().then(|| date(2026, 11, 1)),
                deferred_until: None,
                deferral_reason: None,
                objection_heard_on: None,
                consent_on: None,
                art87_case: None,
                art87_date: None,
            },
            required_days: required,
            given_days: given,
        }
    }

    /// TC-NT-01: the worker resigns an indefinite contract, owes 30 days, leaves after 10; actual
    /// wage 9,000: he owes 20 days = 6,000.00 (Art. 76). Nothing is owed TO him.
    #[test]
    fn tc_nt_01_the_worker_owes_the_missing_notice() {
        let case = facts(
            ExitLegalReason::Resignation,
            ExitInitiatedBy::Employee,
            30,
            10,
        );
        let last = case.terms.last_working_day;
        let money = notice_money(&case, false, 900_000, last);
        assert_eq!(money.exit.notice_owed_by, Some(ExitNoticeSide::Employee));
        assert_eq!(money.exit.notice_shortfall_days, 20);
        assert_eq!(money.exit.wage_base.halalas(), 900_000);
        assert_eq!(money.exit.notice_owed_calculated.halalas(), 600_000);
        assert_eq!(money.notice_pay, 0);
        assert!(!money.exit.released_by_consent);
        // R6: the worker ended it: two weeks from the last working day.
        assert_eq!(
            money.exit.due_by.as_naive(),
            last + chrono::Duration::days(14)
        );
    }

    /// TC-NT-02: the employer ends an indefinite contract without notice; wage 9,000: notice pay
    /// 60 days = 18,000.00. The worker owes nothing.
    #[test]
    fn tc_nt_02_the_employer_pays_the_missing_notice() {
        assert_eq!(notice_amount(900_000, 60), 1_800_000);
        // Told on his last day: the day of the notice is not a day of notice (R2), so no day was
        // given and all 60 are paid.
        let case = facts(
            ExitLegalReason::EmployerWithNotice,
            ExitInitiatedBy::Employer,
            60,
            0,
        );
        assert_eq!(case.terms.last_working_day, case.terms.notice_date);
        let last = case.terms.last_working_day;
        let money = notice_money(&case, false, 900_000, last);
        assert_eq!(money.exit.notice_owed_by, Some(ExitNoticeSide::Employer));
        assert_eq!(money.exit.notice_shortfall_days, 60);
        assert_eq!(money.notice_pay, 1_800_000);
        assert_eq!(money.exit.notice_owed_calculated.halalas(), 0);
        // R6: the employer ended it: one week.
        assert_eq!(
            money.exit.due_by.as_naive(),
            last + chrono::Duration::days(7)
        );
    }

    /// R2: a partial notice pays the missing part only; a kept notice pays nothing; halalas are
    /// rounded half up (wage / 30 is not whole).
    #[test]
    fn only_the_missing_part_is_paid() {
        assert_eq!(notice_amount(900_000, 0), 0);
        assert_eq!(notice_amount(900_000, 1), 30_000);
        // 10,000 / 30 × 7 = 2,333.33.
        assert_eq!(notice_amount(1_000_000, 7), 233_333);
        // 10,000 / 30 × 20 = 6,666.67.
        assert_eq!(notice_amount(1_000_000, 20), 666_667);
        assert_eq!(notice_amount(-5, 10), 0);
        assert_eq!(notice_amount(900_000, -3), 0);
        let kept = facts(
            ExitLegalReason::EmployerWithNotice,
            ExitInitiatedBy::Employer,
            60,
            75,
        );
        let money = notice_money(&kept, false, 900_000, kept.terms.last_working_day);
        assert_eq!((money.exit.notice_shortfall_days, money.notice_pay), (0, 0));
    }

    /// No notice money on a fixed term (R-NT-05), for a reason without notice, or by mutual
    /// agreement (the card gives no side that pays).
    #[test]
    fn no_notice_money_without_a_side_that_owes_it() {
        let resignation = facts(
            ExitLegalReason::Resignation,
            ExitInitiatedBy::Employee,
            0,
            10,
        );
        let last = resignation.terms.last_working_day;
        let fixed = notice_money(&resignation, true, 900_000, last);
        assert_eq!(fixed.exit.notice_owed_by, None);
        assert_eq!(
            (
                fixed.exit.notice_owed_calculated.halalas(),
                fixed.notice_pay
            ),
            (0, 0)
        );
        for (reason, by) in [
            (ExitLegalReason::DismissalArt80, ExitInitiatedBy::Employer),
            (ExitLegalReason::Probation, ExitInitiatedBy::Employer),
            (
                ExitLegalReason::EmployeeLeavesArt81,
                ExitInitiatedBy::Employee,
            ),
            (ExitLegalReason::DeathOrIncapacity, ExitInitiatedBy::None),
        ] {
            let money = notice_money(&facts(reason, by, 0, 0), false, 900_000, last);
            assert_eq!(
                (
                    money.exit.notice_owed_calculated.halalas(),
                    money.notice_pay
                ),
                (0, 0),
                "{reason:?}"
            );
        }
        let mut agreed = facts(
            ExitLegalReason::MutualAgreement,
            ExitInitiatedBy::Both,
            30,
            10,
        );
        agreed.terms.notice_days = Some(30);
        let money = notice_money(&agreed, false, 900_000, last);
        assert_eq!(money.exit.notice_owed_by, Some(ExitNoticeSide::Agreed));
        assert_eq!(money.exit.notice_shortfall_days, 20);
        assert_eq!(
            (
                money.exit.notice_owed_calculated.halalas(),
                money.notice_pay
            ),
            (0, 0)
        );
        // R6: both ended it: the stricter week (Q-E3).
        assert_eq!(
            money.exit.due_by.as_naive(),
            last + chrono::Duration::days(7)
        );
    }

    /// Q-E5: with the worker's written consent to leave early the missing days are no debt.
    #[test]
    fn consent_releases_the_worker_from_his_notice() {
        let mut case = facts(
            ExitLegalReason::Resignation,
            ExitInitiatedBy::Employee,
            30,
            10,
        );
        case.terms.consent_on = Some(date(2026, 11, 2));
        let money = notice_money(&case, false, 900_000, case.terms.last_working_day);
        assert!(money.exit.released_by_consent);
        assert_eq!(money.exit.notice_owed_calculated.halalas(), 0);
        assert_eq!(money.exit.notice_shortfall_days, 20);
    }

    /// R6 (Art. 88) from the side that ended it, per reason group.
    #[test]
    fn the_due_date_follows_who_ended_it() {
        let last = date(2026, 11, 30);
        let due = |reason, by| {
            let mut case = facts(reason, by, 0, 1);
            case.terms.last_working_day = last;
            notice_money(&case, false, 0, last).exit.due_by.as_naive()
        };
        let week = date(2026, 12, 7);
        let two_weeks = date(2026, 12, 14);
        for (reason, by, expected) in [
            (
                ExitLegalReason::EmployerWithNotice,
                ExitInitiatedBy::Employer,
                week,
            ),
            (
                ExitLegalReason::EmployerNoValidReason,
                ExitInitiatedBy::Employer,
                week,
            ),
            (ExitLegalReason::Closure, ExitInitiatedBy::Employer, week),
            (
                ExitLegalReason::DismissalArt80,
                ExitInitiatedBy::Employer,
                week,
            ),
            (ExitLegalReason::Probation, ExitInitiatedBy::Employer, week),
            (
                ExitLegalReason::Probation,
                ExitInitiatedBy::Employee,
                two_weeks,
            ),
            (
                ExitLegalReason::Resignation,
                ExitInitiatedBy::Employee,
                two_weeks,
            ),
            (
                ExitLegalReason::EmployeeLeavesArt81,
                ExitInitiatedBy::Employee,
                two_weeks,
            ),
            (
                ExitLegalReason::DeathOrIncapacity,
                ExitInitiatedBy::None,
                week,
            ),
            (ExitLegalReason::Retirement, ExitInitiatedBy::None, week),
            (ExitLegalReason::FixedTermEnd, ExitInitiatedBy::None, week),
            (ExitLegalReason::ForceMajeure, ExitInitiatedBy::None, week),
            (
                ExitLegalReason::MutualAgreement,
                ExitInitiatedBy::Both,
                week,
            ),
        ] {
            assert_eq!(due(reason, by), expected, "{reason:?} by {by:?}");
        }
    }

    /// TC-A77-01: indefinite contract, 4.5 years, wage 10,000: 15 × 4.5 = 67.5 days × 333.333 =
    /// 22,500.00, above the minimum of 20,000.
    #[test]
    fn tc_a77_01_fifteen_days_a_year() {
        // 4.5 years exactly, with a 360-day service year (1,620 days).
        let exact = compensation(
            1_000_000,
            CompensationTerm::Indefinite {
                service_days: 1_620,
                days_per_year: 360,
            },
            None,
        );
        assert_eq!(exact.amount, 2_250_000);
        assert_eq!(exact.basis, CompensationBasis::YearsOfService);
        assert_eq!(exact.days, Some(1_620));
        // With the default 365-day year 4.5 years are 1,642.5 days: the day before and after.
        let around = |service_days| {
            compensation(
                1_000_000,
                CompensationTerm::Indefinite {
                    service_days,
                    days_per_year: 365,
                },
                None,
            )
            .amount
        };
        // 10,000 × 15 × 1,642 / (30 × 365) = 22,493.15; × 1,643 = 22,506.85.
        assert_eq!(around(1_642), 2_249_315);
        assert_eq!(around(1_643), 2_250_685);
    }

    /// TC-A77-02: indefinite contract, 1.5 years, wage 6,000: 22.5 days × 200 = 4,500 is below the
    /// minimum of two months: 12,000.00.
    #[test]
    fn tc_a77_02_never_less_than_two_months() {
        let low = compensation(
            600_000,
            CompensationTerm::Indefinite {
                service_days: 540,
                days_per_year: 360,
            },
            None,
        );
        assert_eq!(low.amount, 1_200_000);
        assert_eq!(low.basis, CompensationBasis::Minimum);
        assert_eq!(low.days, Some(60));
        // Exactly two months by the formula is the formula's amount, not "the minimum":
        // 15 days a year × 4 years = 60 days.
        let edge = compensation(
            600_000,
            CompensationTerm::Indefinite {
                service_days: 1_440,
                days_per_year: 360,
            },
            None,
        );
        assert_eq!(edge.amount, 1_200_000);
        assert_eq!(edge.basis, CompensationBasis::YearsOfService);
        // No service at all still gives the minimum.
        let none = compensation(
            600_000,
            CompensationTerm::Indefinite {
                service_days: 0,
                days_per_year: 365,
            },
            None,
        );
        assert_eq!(none.amount, 1_200_000);
    }

    /// TC-A77-03: fixed term with 8 months left, wage 5,000: 40,000.00.
    #[test]
    fn tc_a77_03_the_rest_of_a_fixed_term() {
        // Last day 2026-04-30, the term ends 2026-12-31: May to December.
        let left = remaining_term_days(date(2026, 4, 30), date(2026, 12, 31));
        assert_eq!(left, 240);
        let rest = compensation(
            500_000,
            CompensationTerm::Fixed {
                remaining_days: left,
            },
            None,
        );
        assert_eq!(rest.amount, 4_000_000);
        assert_eq!(rest.basis, CompensationBasis::RemainingTerm);
        assert_eq!(rest.days, Some(240));
        // One month left is below two months' wage: the minimum.
        let short = compensation(
            500_000,
            CompensationTerm::Fixed { remaining_days: 30 },
            None,
        );
        assert_eq!(short.amount, 1_000_000);
        assert_eq!(short.basis, CompensationBasis::Minimum);
        // Months and days: 2026-10-16 .. 2026-12-31 = 2 months and 16 days = 76 days of wage.
        assert_eq!(
            remaining_term_days(date(2026, 10, 15), date(2026, 12, 31)),
            76
        );
        // 5,000 / 30 × 76 = 12,666.67.
        assert_eq!(
            compensation(
                500_000,
                CompensationTerm::Fixed { remaining_days: 76 },
                None
            )
            .amount,
            1_266_667
        );
        // The term is over on the last day, or before it: nothing is left.
        assert_eq!(
            remaining_term_days(date(2026, 12, 31), date(2026, 12, 31)),
            0
        );
        assert_eq!(
            remaining_term_days(date(2027, 1, 15), date(2026, 12, 31)),
            0
        );
    }

    /// R5: the amount the contract fixes stands as HR typed it, also below the minimum (Art. 77
    /// sets the minimum for its paragraphs 1 and 2 only).
    #[test]
    fn the_contract_amount_replaces_the_law() {
        let typed = compensation(
            1_000_000,
            CompensationTerm::Indefinite {
                service_days: 1_620,
                days_per_year: 360,
            },
            Some(500_000),
        );
        assert_eq!(typed.amount, 500_000);
        assert_eq!(typed.basis, CompensationBasis::ContractAmount);
        assert_eq!(typed.days, None);
    }

    /// The open questions keep their product reading until counsel answers.
    #[test]
    fn the_open_questions_keep_the_product_reading() {
        const {
            assert!(NOTICE_AND_COMPENSATION_NEED_HR_CONFIRMATION);
            assert!(WAGE_DAYS_PER_MONTH == 30);
            assert!(ART77_DAYS_PER_YEAR == 15);
            assert!(ART77_MINIMUM_MONTHS == 2);
        }
        assert_eq!(CompensationBasis::Minimum.code(), "MINIMUM_2_MONTHS");
    }
}
