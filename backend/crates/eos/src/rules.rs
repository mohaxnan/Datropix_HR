//! End-of-service rules as DATA (card T-0122, Saudi Labour Law Art. 84, 85, 111) and the pure
//! arithmetic of one settlement.
//!
//! - Art. 84: half a month's wage for each of the first five years, a full month for each later
//!   year; parts of a year count pro rata (by days);
//! - Art. 85: on resignation the award is reduced: under 2 years nothing, 2 to 5 years (5 included)
//!   one third, more than 5 to under 10 years two thirds, 10 years or more the full award (T-0128:
//!   the text reads "not less than two … and not more than five" → exactly 5 years is one third);
//! - Art. 80 dismissal: no award; the other termination types: the full award (each type maps to
//!   FULL / NONE / RESIGNATION_TIERS in the rules, so a company can follow counsel's reading);
//! - Art. 111: unused annual leave is paid out at the wage (`leave_wage_components`).
//!
//! The wage base is the last contract's components listed in `wage_components`: by default the last
//! ACTUAL wage (Arts. 2, 84) = basic + housing + the other regular cash allowances (T-0128; before:
//! basic + housing). The recurring allowances of the employee beyond the contract always count (T-0280 S4a, [`crate::wage`]).
//! Every value is stored per tenant in `eos_rules` (effective-dated) and seeded from [`default_rules`], flagged "verify before production".
//!
//! A new version may give more than the law, never less ([`EosRules::below_legal_minimum`], T-0290). A version saved
//! before that check keeps its values and is listed with what is below.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::FieldProblem;

/// How the award applies to a termination type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AwardPolicy {
    Full,
    None,
    /// The Art. 85 fractions by completed service.
    ResignationTiers,
}

/// Why the employment ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TerminationType {
    /// A fixed-term contract ended.
    ContractEnd,
    /// The employer ended the contract (not under Art. 80).
    EmployerTermination,
    /// Dismissal under Art. 80 (no award).
    #[serde(rename = "ART_80_DISMISSAL")]
    Art80Dismissal,
    /// The employee left under Art. 81 (employer's breach): full award.
    #[serde(rename = "ART_81_EMPLOYEE_EXIT")]
    Art81EmployeeExit,
    /// The employee resigned (Art. 85 fractions).
    Resignation,
    Retirement,
    Death,
    ForceMajeure,
    /// T-0152: a resignation that keeps the full award (Art. 87: marriage, birth, force majeure).
    #[serde(rename = "RESIGNATION_ART_87")]
    ResignationArt87,
    /// T-0152: the employer ended it without a valid reason (Art. 77): full award.
    #[serde(rename = "ART_77_UNLAWFUL")]
    Art77Unlawful,
    /// T-0152: ended during probation (Arts. 53, 54): no award.
    Probation,
    /// T-0152: ended by mutual agreement (Art. 74(1)): full award.
    MutualAgreement,
    /// T-0152: closure, end of the activity, bankruptcy (Art. 74(6)–(7 bis)): full award.
    Closure,
}

impl TerminationType {
    pub const ALL: [TerminationType; 13] = [
        TerminationType::ContractEnd,
        TerminationType::EmployerTermination,
        TerminationType::Art80Dismissal,
        TerminationType::Art81EmployeeExit,
        TerminationType::Resignation,
        TerminationType::Retirement,
        TerminationType::Death,
        TerminationType::ForceMajeure,
        TerminationType::ResignationArt87,
        TerminationType::Art77Unlawful,
        TerminationType::Probation,
        TerminationType::MutualAgreement,
        TerminationType::Closure,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            TerminationType::ContractEnd => "CONTRACT_END",
            TerminationType::EmployerTermination => "EMPLOYER_TERMINATION",
            TerminationType::Art80Dismissal => "ART_80_DISMISSAL",
            TerminationType::Art81EmployeeExit => "ART_81_EMPLOYEE_EXIT",
            TerminationType::Resignation => "RESIGNATION",
            TerminationType::Retirement => "RETIREMENT",
            TerminationType::Death => "DEATH",
            TerminationType::ForceMajeure => "FORCE_MAJEURE",
            TerminationType::ResignationArt87 => "RESIGNATION_ART_87",
            TerminationType::Art77Unlawful => "ART_77_UNLAWFUL",
            TerminationType::Probation => "PROBATION",
            TerminationType::MutualAgreement => "MUTUAL_AGREEMENT",
            TerminationType::Closure => "CLOSURE",
        }
    }

    /// The law's award policy of this type (R-EOS-01..13; T-0152 R4): no award after an Art. 80
    /// dismissal or during probation, the Art. 85 fractions on a plain resignation, else the full
    /// award. Seeds [`default_rules`] and completes rules versions written before a type existed.
    pub const fn default_policy(self) -> AwardPolicy {
        match self {
            TerminationType::Art80Dismissal | TerminationType::Probation => AwardPolicy::None,
            TerminationType::Resignation => AwardPolicy::ResignationTiers,
            _ => AwardPolicy::Full,
        }
    }

    /// The article that gives this type its award.
    const fn award_article(self) -> &'static str {
        match self {
            TerminationType::Resignation => "85",
            TerminationType::Art81EmployeeExit => "81",
            TerminationType::ResignationArt87 => "87",
            _ => "84",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.db_value() == value)
    }
}

/// A contract wage component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WageComponent {
    Basic,
    Housing,
    Other,
}

/// From `min_years` of service on (or only when the service EXCEEDS `min_years`, with
/// `exceeding`), `numerator / denominator` of the award is paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ResignationTier {
    pub min_years: i64,
    pub numerator: i64,
    pub denominator: i64,
    /// true: the tier applies only when the service is MORE than `min_years` (Art. 85: two thirds
    /// for more than 5 years). Default false (`min_years` or more). T-0128.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(default = false))]
    pub exceeding: bool,
}

/// One value of a rules version that gives the employee less than the Labour Law (T-0290).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosRuleBelowLaw {
    /// The value inside `rules`: `first_rate_bp`, `resignation_tiers`, `awards.RETIREMENT` …
    pub field: String,
    /// The article of the Labour Law it goes below, e.g. "84".
    pub article: String,
}

/// The rules (one version).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EosRules {
    /// Days of a service year (pro rata of partial years), 360–366; a new version 365 at most.
    pub days_per_year: i64,
    /// Years paid at `first_rate_bp` (Art. 84: 5).
    pub first_years: i64,
    /// Share of a month's wage per year in the first period, basis points (Art. 84: 5000 = half).
    pub first_rate_bp: i64,
    /// Share of a month's wage per later year, basis points (Art. 84: 10000 = full month).
    pub after_rate_bp: i64,
    /// The wage base of the award (default the last actual wage: basic + housing + other; a new version names all three). Recurring allowances beyond the
    /// contract always count as well.
    pub wage_components: Vec<WageComponent>,
    /// The wage the unused annual leave is paid at (default basic + housing + other; a new version names all three). Recurring allowances beyond
    /// the contract always count as well.
    pub leave_wage_components: Vec<WageComponent>,
    /// The day wage of the leave encashment = monthly wage / this (default 30, the most a new version may have).
    pub leave_days_per_month: i64,
    /// Art. 85, ascending by `min_years`; the first tier must start at 0.
    pub resignation_tiers: Vec<ResignationTier>,
    /// The award policy of EVERY termination type.
    pub awards: BTreeMap<TerminationType, AwardPolicy>,
}

/// The law's defaults (seeded per tenant on first use, flagged "verify before production").
pub fn default_rules() -> EosRules {
    let awards = TerminationType::ALL
        .into_iter()
        .map(|t| (t, t.default_policy()))
        .collect();
    EosRules {
        days_per_year: 365,
        first_years: 5,
        first_rate_bp: 5_000,
        after_rate_bp: 10_000,
        // Arts. 2 / 84: the last actual wage (T-0128, LEGAL L127-12; counsel confirms, T-0003).
        wage_components: vec![
            WageComponent::Basic,
            WageComponent::Housing,
            WageComponent::Other,
        ],
        leave_wage_components: vec![
            WageComponent::Basic,
            WageComponent::Housing,
            WageComponent::Other,
        ],
        leave_days_per_month: 30,
        resignation_tiers: vec![
            ResignationTier {
                min_years: 0,
                numerator: 0,
                denominator: 1,
                exceeding: false,
            },
            ResignationTier {
                min_years: 2,
                numerator: 1,
                denominator: 3,
                exceeding: false,
            },
            // "more than five years" (T-0128, LEGAL L127-13): exactly 5 years stays at 1/3.
            ResignationTier {
                min_years: 5,
                numerator: 2,
                denominator: 3,
                exceeding: true,
            },
            ResignationTier {
                min_years: 10,
                numerator: 1,
                denominator: 1,
                exceeding: false,
            },
        ],
        awards,
    }
}

impl EosRules {
    /// Gives every termination type this version does not name the law's policy
    /// ([`TerminationType::default_policy`]) and returns the types added. Versions written before
    /// T-0152 name 8 of the 13 types; whoever adds a type must have it verified
    /// (`needs_verification`), because the company never chose it.
    pub fn complete_awards(&mut self) -> Vec<TerminationType> {
        let missing: Vec<TerminationType> = TerminationType::ALL
            .into_iter()
            .filter(|t| !self.awards.contains_key(t))
            .collect();
        for t in &missing {
            self.awards.insert(*t, t.default_policy());
        }
        missing
    }

    /// Every problem of this version (empty = valid).
    pub fn problems(&self) -> Vec<FieldProblem> {
        let mut problems = Vec::new();
        let mut bad =
            |field: &str, code: &'static str| problems.push((format!("rules.{field}"), code));
        if !(360..=366).contains(&self.days_per_year) {
            bad("days_per_year", "OUT_OF_RANGE");
        }
        if !(0..=50).contains(&self.first_years) {
            bad("first_years", "OUT_OF_RANGE");
        }
        if !(0..=20_000).contains(&self.first_rate_bp) {
            bad("first_rate_bp", "OUT_OF_RANGE");
        }
        if !(0..=20_000).contains(&self.after_rate_bp) {
            bad("after_rate_bp", "OUT_OF_RANGE");
        }
        if !(28..=31).contains(&self.leave_days_per_month) {
            bad("leave_days_per_month", "OUT_OF_RANGE");
        }
        if self.wage_components.is_empty() || !distinct(&self.wage_components) {
            bad("wage_components", "INVALID_VALUE");
        }
        if self.leave_wage_components.is_empty() || !distinct(&self.leave_wage_components) {
            bad("leave_wage_components", "INVALID_VALUE");
        }
        let tiers = &self.resignation_tiers;
        let tiers_ok = !tiers.is_empty()
            && tiers.len() <= 10
            && tiers[0].min_years == 0
            && tiers.windows(2).all(|w| w[0].min_years < w[1].min_years)
            && tiers.iter().all(|t| {
                t.denominator > 0
                    && t.denominator <= 100
                    && (0..=t.denominator).contains(&t.numerator)
                    && t.min_years <= 50
            });
        if !tiers_ok {
            bad("resignation_tiers", "INVALID_VALUE");
        }
        if TerminationType::ALL
            .iter()
            .any(|t| !self.awards.contains_key(t))
        {
            bad("awards", "MISSING_TYPE");
        }
        problems
    }

    /// Every value that gives less than the Labour Law (empty = none; T-0290). Only for a version without
    /// [`EosRules::problems`]: a value out of range has no meaning to compare.
    ///
    /// - Art. 84: a service year is 365 days at most (366 would pay a year of 365 days less than a year); the award
    ///   before any reduction is never below half a month for each of the first five years and a month for each later
    ///   one, after any number of days: a version with a shorter year reaches every step earlier, so a slightly lower rate can
    ///   still be enough (q1059-4); its wage has every part of the contract;
    /// - Art. 85: on resignation never a smaller part than nothing / 1/3 / 2/3 / all; only a resignation is reduced, and
    ///   only an Art. 80 dismissal and the end of a probation may have no award;
    /// - Arts. 109, 111: the leave balance is paid at the full wage, a day = a month / 30 at most.
    pub fn below_legal_minimum(&self) -> Vec<EosRuleBelowLaw> {
        let mut below = Vec::new();
        let mut less = |field: String, article: &str| {
            below.push(EosRuleBelowLaw {
                field,
                article: article.to_owned(),
            });
        };
        let law = default_rules();
        if self.days_per_year > law.days_per_year {
            less("days_per_year".to_owned(), "84");
        }
        // The law's year is 365 days. A longer one of the company has its own check, so the rest is compared with that one.
        let year = law.days_per_year.max(self.days_per_year);
        // Both awards are straight lines over the days that bend once: the company's after `first_years` of its years, the law's
        // after 5 of 365 days. So it is enough to compare how they start, how they go on, and the company's bend when it comes
        // later than the law's. Every rate is per its own year, so the sides are multiplied with the other one's days.
        let first_rate_low = self.first_years > 0
            && self.first_rate_bp * year < law.first_rate_bp * self.days_per_year;
        let later_rate_low = self.after_rate_bp * year < law.after_rate_bp * self.days_per_year;
        let bend = self.first_years * self.days_per_year;
        let law_bend = law.first_years * year;
        let at_the_bend =
            law.first_years * law.first_rate_bp * year + (bend - law_bend) * law.after_rate_bp;
        // A first rate that is too low is judged as if it were just enough: when the years are still too many then, both are
        // named at once (q1059-8).
        let enough = (law.first_rate_bp * self.days_per_year + year - 1) / year;
        if bend > law_bend && self.first_years * self.first_rate_bp.max(enough) * year < at_the_bend
        {
            less("first_years".to_owned(), "84");
        }
        if first_rate_low {
            less("first_rate_bp".to_owned(), "84");
        }
        if later_rate_low {
            less("after_rate_bp".to_owned(), "84");
        }
        let full = |components: &[WageComponent]| {
            law.wage_components
                .iter()
                .all(|component| components.contains(component))
        };
        if !full(&self.wage_components) {
            less("wage_components".to_owned(), "84");
        }
        if !full(&self.leave_wage_components) {
            less("leave_wage_components".to_owned(), "111");
        }
        if self.leave_days_per_month > law.leave_days_per_month {
            less("leave_days_per_month".to_owned(), "111");
        }
        if self.resigning_gives_less_than(&EosRules {
            days_per_year: year,
            ..law.clone()
        }) {
            less("resignation_tiers".to_owned(), "85");
        }
        for (termination, policy) in &self.awards {
            let enough = match termination.default_policy() {
                AwardPolicy::None => true,
                AwardPolicy::ResignationTiers => *policy != AwardPolicy::None,
                AwardPolicy::Full => *policy == AwardPolicy::Full,
            };
            if !enough {
                less(
                    format!("awards.{}", termination.db_value()),
                    termination.award_article(),
                );
            }
        }
        below
    }

    /// The values that give more than the Labour Law asks for, named as in [`EosRules::below_legal_minimum`]: a correction that
    /// lowers one of them takes something the company had given (q1079-5).
    pub fn above_legal_minimum(&self) -> Vec<String> {
        let law = default_rules();
        let mut above = Vec::new();
        let mut more = |field: &str, yes: bool| {
            if yes {
                above.push(field.to_owned());
            }
        };
        more("days_per_year", self.days_per_year < law.days_per_year);
        more("first_years", self.first_years < law.first_years);
        more(
            "first_rate_bp",
            self.first_years > 0 && self.first_rate_bp > law.first_rate_bp,
        );
        more("after_rate_bp", self.after_rate_bp > law.after_rate_bp);
        more(
            "leave_days_per_month",
            self.leave_days_per_month < law.leave_days_per_month,
        );
        // In the years of this version: a shorter year is named by itself.
        let law = EosRules {
            days_per_year: self.days_per_year,
            ..law
        };
        more("resignation_tiers", law.resigning_gives_less_than(self));
        for (termination, policy) in &self.awards {
            let yes = match termination.default_policy() {
                AwardPolicy::None => *policy != AwardPolicy::None,
                AwardPolicy::ResignationTiers => *policy == AwardPolicy::Full,
                AwardPolicy::Full => false,
            };
            more(&format!("awards.{}", termination.db_value()), yes);
        }
        above
    }

    /// Is there a number of days after which a resignation pays a smaller part than under `law`? The part changes only at a
    /// tier of one of the two, on that day or on the day after it, each in its own years.
    fn resigning_gives_less_than(&self, law: &EosRules) -> bool {
        let steps = |rules: &EosRules| {
            let year = rules.days_per_year;
            let tiers = rules.resignation_tiers.iter();
            tiers.map(|tier| tier.min_years * year).collect::<Vec<_>>()
        };
        [steps(self), steps(law)]
            .concat()
            .into_iter()
            .flat_map(|day| [day, day + 1])
            .any(|days| {
                let own = fraction_for(self, AwardPolicy::ResignationTiers, days);
                let due = fraction_for(law, AwardPolicy::ResignationTiers, days);
                own.0 * due.1 < due.0 * own.1
            })
    }
}

fn distinct(components: &[WageComponent]) -> bool {
    components
        .iter()
        .enumerate()
        .all(|(i, c)| !components[..i].contains(c))
}

/// The wage of the last working day (halalas per month).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContractWage {
    pub basic: i64,
    pub housing: i64,
    pub other: i64,
    /// Every recurring allowance of the employee beyond the contract (T-0280 S4a).
    pub allowances: i64,
}

impl ContractWage {
    /// The parts of the contract that `components` names, and always the recurring allowances: no rule leaves them out.
    pub fn of(&self, components: &[WageComponent]) -> i64 {
        let contract: i64 = components
            .iter()
            .map(|c| match c {
                WageComponent::Basic => self.basic,
                WageComponent::Housing => self.housing,
                WageComponent::Other => self.other,
            })
            .sum();
        contract + self.allowances
    }
}

/// One day of leave in the unit of [`EosInput::leave_available_exact`].
pub const LEAVE_EXACT_PER_DAY: i64 = leave::payroll::EXACT_UNITS_PER_DAY;

/// Everything one settlement needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EosInput {
    /// Hire date … last working day, inclusive.
    pub service_days: i64,
    pub termination: TerminationType,
    pub wage: ContractWage,
    /// Unused annual leave on the last working day (hundredths of a day), as the balance shows it: the quantity
    /// of the leave line.
    pub leave_available_x100: i64,
    /// The same days at full precision, in 1/36500 of a day (`leave::payroll::AnnualDays::exact`): what the
    /// encashment is paid on, rounded once, on the money (≤ 0 pays nothing). `None` = only the hundredths are
    /// known; they are then paid as they are.
    pub leave_available_exact: Option<i64>,
    /// Outstanding loans the settlement deducts (halalas).
    pub loan_outstanding: i64,
}

impl EosInput {
    /// The leave days the encashment is paid on, in 1/36500 of a day, never below 0.
    pub fn leave_exact(&self) -> i64 {
        self.leave_available_exact
            .unwrap_or_else(|| {
                self.leave_available_x100
                    .saturating_mul(LEAVE_EXACT_PER_DAY / 100)
            })
            .max(0)
    }
}

/// The unit of a line's quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QuantityUnit {
    /// Days of service.
    Days,
    /// Hundredths of a leave day.
    DaysX100,
}

/// Earning or deduction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EosLineKind {
    Earning,
    Deduction,
}

/// One self-describing settlement line (ADR-0005).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosLine {
    /// EOS_FIRST_PERIOD, EOS_LATER_PERIOD, RESIGNATION_REDUCTION, NO_AWARD, LEAVE_ENCASHMENT, LOAN_OUTSTANDING,
    /// CUSTODY_CHARGE, and since T-0152 NOTICE_PAY, NOTICE_OWED, ART_77_COMPENSATION; AWARD_BY_FORMULA and LEAVE_BY_FORMULA
    /// (T-0290 S-B): what the formula of his pay group gives above the lines of the rules.
    pub code: String,
    pub kind: EosLineKind,
    /// Halalas, ≥ 0 (the kind gives the direction).
    pub amount: i64,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub quantity: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub unit: Option<QuantityUnit>,
    /// The rate or fraction applied, e.g. "5000bp" or "1/3"; of a notice line "1/30" (a day of the
    /// monthly wage); of the Art. 77 line how it was reached: CONTRACT_AMOUNT, 15_DAYS_PER_YEAR,
    /// REMAINING_TERM, MINIMUM_2_MONTHS or GROUP_FORMULA.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub rate: Option<String>,
    /// The monthly wage the line was calculated from (halalas), kept so a sheet shows it without
    /// calculating again (T-0152); absent on a line that uses no wage and on lines stored before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wage_base: Option<i64>,
}

/// The calculated amounts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EosResult {
    pub wage_base: i64,
    pub leave_wage: i64,
    /// The Art. 84 award before the resignation reduction.
    pub full_award: i64,
    /// (numerator, denominator) applied to the full award.
    pub fraction: (i64, i64),
    pub award: i64,
    pub leave_encashment: i64,
    pub loan_deduction: i64,
    pub net: i64,
    pub lines: Vec<EosLine>,
}

/// `value × numerator / denominator`, rounded half away from zero (0 for a zero denominator).
pub fn mul_div(value: i128, numerator: i128, denominator: i128) -> i64 {
    if denominator == 0 {
        return 0;
    }
    let product = value * numerator;
    let half = denominator.abs() / 2;
    let rounded = if (product >= 0) == (denominator > 0) {
        (product.abs() + half) / denominator.abs()
    } else {
        -((product.abs() + half) / denominator.abs())
    };
    i64::try_from(rounded).unwrap_or(if rounded > 0 { i64::MAX } else { i64::MIN })
}

/// The fraction of the award for `policy` after `service_days`.
pub fn fraction_for(rules: &EosRules, policy: AwardPolicy, service_days: i64) -> (i64, i64) {
    match policy {
        AwardPolicy::Full => (1, 1),
        AwardPolicy::None => (0, 1),
        AwardPolicy::ResignationTiers => rules
            .resignation_tiers
            .iter()
            .rev()
            .find(|t| {
                let threshold = t.min_years * rules.days_per_year;
                if t.exceeding {
                    service_days > threshold
                } else {
                    service_days >= threshold
                }
            })
            .map_or((0, 1), |t| (t.numerator, t.denominator)),
    }
}

/// The settlement of one employee (pure).
pub fn calculate(rules: &EosRules, input: &EosInput) -> EosResult {
    let wage_base = input.wage.of(&rules.wage_components);
    let leave_wage = input.wage.of(&rules.leave_wage_components);
    let days = input.service_days.max(0);
    let first_days = days.min(rules.first_years * rules.days_per_year);
    let later_days = days - first_days;
    let per_year = i128::from(rules.days_per_year) * 10_000;
    let first = mul_div(
        i128::from(wage_base),
        i128::from(rules.first_rate_bp) * i128::from(first_days),
        per_year,
    );
    let later = mul_div(
        i128::from(wage_base),
        i128::from(rules.after_rate_bp) * i128::from(later_days),
        per_year,
    );
    let full_award = first + later;
    let policy = rules
        .awards
        .get(&input.termination)
        .copied()
        .unwrap_or(input.termination.default_policy());
    let fraction = fraction_for(rules, policy, days);
    let award = mul_div(
        i128::from(full_award),
        i128::from(fraction.0),
        i128::from(fraction.1),
    );
    let leave_x100 = input.leave_available_x100.max(0);
    let leave_exact = input.leave_exact();
    let leave_encashment = mul_div(
        i128::from(leave_wage),
        i128::from(leave_exact),
        i128::from(rules.leave_days_per_month) * i128::from(LEAVE_EXACT_PER_DAY),
    );
    let loan_deduction = input.loan_outstanding.max(0);
    let mut lines = vec![EosLine {
        code: "EOS_FIRST_PERIOD".to_owned(),
        kind: EosLineKind::Earning,
        amount: first,
        quantity: Some(first_days),
        unit: Some(QuantityUnit::Days),
        rate: Some(format!("{}bp", rules.first_rate_bp)),
        wage_base: Some(wage_base),
    }];
    if later_days > 0 {
        lines.push(EosLine {
            code: "EOS_LATER_PERIOD".to_owned(),
            kind: EosLineKind::Earning,
            amount: later,
            quantity: Some(later_days),
            unit: Some(QuantityUnit::Days),
            rate: Some(format!("{}bp", rules.after_rate_bp)),
            wage_base: Some(wage_base),
        });
    }
    if award != full_award {
        lines.push(EosLine {
            code: if policy == AwardPolicy::None {
                "NO_AWARD".to_owned()
            } else {
                "RESIGNATION_REDUCTION".to_owned()
            },
            kind: EosLineKind::Deduction,
            amount: full_award - award,
            quantity: None,
            unit: None,
            rate: Some(format!("{}/{}", fraction.0, fraction.1)),
            wage_base: None,
        });
    }
    if leave_encashment > 0 {
        lines.push(EosLine {
            code: "LEAVE_ENCASHMENT".to_owned(),
            kind: EosLineKind::Earning,
            amount: leave_encashment,
            quantity: Some(leave_x100),
            unit: Some(QuantityUnit::DaysX100),
            rate: None,
            wage_base: Some(leave_wage),
        });
    }
    if loan_deduction > 0 {
        lines.push(EosLine {
            code: "LOAN_OUTSTANDING".to_owned(),
            kind: EosLineKind::Deduction,
            amount: loan_deduction,
            quantity: None,
            unit: None,
            rate: None,
            wage_base: None,
        });
    }
    EosResult {
        wage_base,
        leave_wage,
        full_award,
        fraction,
        award,
        leave_encashment,
        loan_deduction,
        net: award + leave_encashment - loan_deduction,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(days: i64, termination: TerminationType) -> EosInput {
        EosInput {
            leave_available_exact: None,
            service_days: days,
            termination,
            // 10 000 SAR basic, 2 500 housing, 500 other.
            wage: ContractWage {
                basic: 1_000_000,
                housing: 250_000,
                other: 50_000,
                allowances: 0,
            },
            leave_available_x100: 0,
            loan_outstanding: 0,
        }
    }

    /// TC-PR-03: a contract ended in probation after 2.5 months, wage 6,000: no award (Art. 80(6)),
    /// the earned leave is paid. 75 days × 21/365 = 4.31507 days; the balance shows 4.31, the money is
    /// calculated from the exact days and rounded once: 863.01 (4.31 × 200.00 would be 862.00).
    #[test]
    fn tc_pr_03_probation_pays_no_award_and_the_earned_leave() {
        let rules = default_rules();
        let r = calculate(
            &rules,
            &EosInput {
                service_days: 75,
                termination: TerminationType::Probation,
                wage: ContractWage {
                    basic: 600_000,
                    housing: 0,
                    other: 0,
                    allowances: 0,
                },
                leave_available_x100: 431,
                leave_available_exact: Some(75 * 21 * 100),
                loan_outstanding: 0,
            },
        );
        assert_eq!(r.award, 0);
        assert_eq!(r.fraction.0, 0);
        assert_eq!(r.leave_encashment, 86_301);
        assert_eq!(r.net, 86_301);
        let leave = r
            .lines
            .iter()
            .find(|l| l.code == "LEAVE_ENCASHMENT")
            .unwrap();
        assert_eq!(
            (leave.quantity, leave.wage_base),
            (Some(431), Some(600_000))
        );
    }

    /// The exact days decide the money; without them the hundredths are paid as they are (what every
    /// settlement calculated before T-0152 S2 did). Days below 0 pay nothing, in either count.
    #[test]
    fn leave_is_paid_on_the_exact_days_when_they_are_known() {
        let rules = default_rules();
        let mut i = input(365, TerminationType::ContractEnd);
        // 13 000 SAR / 30 a day. 10.50 days shown.
        i.leave_available_x100 = 1_050;
        assert_eq!(calculate(&rules, &i).leave_encashment, 455_000);
        // The same 10.50 days in the exact unit: the same money.
        i.leave_available_exact = Some(1_050 * 365);
        assert_eq!(calculate(&rules, &i).leave_encashment, 455_000);
        // 10.50 days and 364/365 of a hundredth: 1 300 000 × 383 614 / 1 095 000 = 455 432.15.
        i.leave_available_exact = Some(1_050 * 365 + 364);
        let r = calculate(&rules, &i);
        assert_eq!(r.leave_encashment, 455_432);
        assert_eq!(
            r.lines
                .iter()
                .find(|l| l.code == "LEAVE_ENCASHMENT")
                .unwrap()
                .quantity,
            Some(1_050)
        );
        i.leave_available_exact = Some(-1);
        assert_eq!(calculate(&rules, &i).leave_encashment, 0);
        i.leave_available_exact = None;
        i.leave_available_x100 = -1;
        assert_eq!(calculate(&rules, &i).leave_encashment, 0);
    }

    #[test]
    fn the_defaults_are_valid() {
        assert!(default_rules().problems().is_empty());
    }

    #[test]
    fn half_month_per_year_for_the_first_five_years() {
        let rules = default_rules();
        // Exactly 3 years, contract end: 3 × ½ × 13 000 SAR (basic + housing + other) = 19 500 SAR.
        let r = calculate(&rules, &input(3 * 365, TerminationType::ContractEnd));
        assert_eq!(r.wage_base, 1_300_000);
        assert_eq!(r.award, 1_950_000);
        assert_eq!(r.lines.len(), 1);
    }

    #[test]
    fn a_full_month_per_year_after_five_years() {
        let rules = default_rules();
        // 7 years: 5 × ½ + 2 × 1 = 4.5 months = 58 500 SAR.
        let r = calculate(&rules, &input(7 * 365, TerminationType::Retirement));
        assert_eq!(r.award, 5_850_000);
        assert_eq!(r.lines[1].code, "EOS_LATER_PERIOD");
        assert_eq!(r.lines[1].quantity, Some(2 * 365));
    }

    #[test]
    fn partial_years_count_pro_rata() {
        let rules = default_rules();
        // 1.5 years (547.5 → 547 days): 13 000 × ½ × 547 / 365 = 9 741.10 SAR.
        let r = calculate(&rules, &input(547, TerminationType::ContractEnd));
        assert_eq!(r.award, 974_110);
    }

    #[test]
    fn resignation_fractions_per_article_85() {
        let rules = default_rules();
        let award = |years: i64, extra: i64| {
            calculate(
                &rules,
                &input(years * 365 + extra, TerminationType::Resignation),
            )
            .award
        };
        // Under 2 years: nothing.
        assert_eq!(award(1, 364), 0);
        // 2 years: one third of 2 × ½ month = 1/3 × 13 000 SAR.
        assert_eq!(award(2, 0), 433_333);
        // 4 years: one third of 2 months.
        assert_eq!(award(4, 0), 866_667);
        // Exactly 5 years (T-0128, "not more than five"): still one third of 2.5 months.
        assert_eq!(award(5, 0), 1_083_333);
        // One day more: two thirds of (2.5 months + 1 day at a full month a year).
        // 3 250 000 + 1 300 000 / 365 (3 562) = 3 253 562 × 2/3 = 2 169 041.33.
        assert_eq!(award(5, 1), 2_169_041);
        // 10 years: the full 7.5 months.
        assert_eq!(award(10, 0), 9_750_000);
        // Exactly 2 years is already one third ("not less than two"); a day less is nothing.
        assert_eq!(award(1, 364), 0);
        let r = calculate(&rules, &input(4 * 365, TerminationType::Resignation));
        let reduction = r
            .lines
            .iter()
            .find(|l| l.code == "RESIGNATION_REDUCTION")
            .unwrap();
        assert_eq!(reduction.amount, r.full_award - r.award);
        assert_eq!(reduction.rate.as_deref(), Some("1/3"));
    }

    #[test]
    fn article_80_pays_nothing_but_leave_is_still_paid() {
        let rules = default_rules();
        let mut i = input(12 * 365, TerminationType::Art80Dismissal);
        i.leave_available_x100 = 1_050; // 10.5 days
        let r = calculate(&rules, &i);
        assert_eq!(r.award, 0);
        assert!(r.lines.iter().any(|l| l.code == "NO_AWARD"));
        // 13 000 SAR / 30 × 10.5 = 4 550 SAR.
        assert_eq!(r.leave_encashment, 455_000);
        assert_eq!(r.net, 455_000);
    }

    #[test]
    fn article_81_death_and_retirement_pay_the_full_award() {
        let rules = default_rules();
        for t in [
            TerminationType::Art81EmployeeExit,
            TerminationType::Death,
            TerminationType::Retirement,
            TerminationType::EmployerTermination,
        ] {
            assert_eq!(calculate(&rules, &input(365, t)).award, 650_000);
        }
    }

    #[test]
    fn loans_are_deducted_and_net_may_go_negative() {
        let rules = default_rules();
        let mut i = input(365, TerminationType::ContractEnd);
        i.loan_outstanding = 1_000_000;
        i.leave_available_x100 = -500;
        let r = calculate(&rules, &i);
        assert_eq!(r.leave_encashment, 0);
        assert_eq!(r.loan_deduction, 1_000_000);
        assert_eq!(r.net, 650_000 - 1_000_000);
    }

    #[test]
    fn the_default_wage_base_is_the_last_actual_wage() {
        // T-0128 (Arts. 2 / 84): basic + housing + the other regular allowances.
        let rules = default_rules();
        assert_eq!(
            rules.wage_components,
            vec![
                WageComponent::Basic,
                WageComponent::Housing,
                WageComponent::Other
            ]
        );
        let r = calculate(&rules, &input(365, TerminationType::ContractEnd));
        assert_eq!(r.wage_base, 1_300_000);
        // The old basic + housing base is still a per-component choice.
        let mut old = default_rules();
        old.wage_components = vec![WageComponent::Basic, WageComponent::Housing];
        assert_eq!(
            calculate(&old, &input(365, TerminationType::ContractEnd)).award,
            625_000
        );
    }

    #[test]
    fn a_tier_without_exceeding_reads_as_min_years_or_more() {
        // Rules stored before T-0128 have no `exceeding`: it defaults to false.
        let tier: ResignationTier = serde_json::from_value(
            serde_json::json!({"min_years": 5, "numerator": 2, "denominator": 3}),
        )
        .unwrap();
        assert!(!tier.exceeding);
        let mut rules = default_rules();
        rules.resignation_tiers[2] = tier;
        assert_eq!(
            fraction_for(&rules, AwardPolicy::ResignationTiers, 5 * 365),
            (2, 3)
        );
        assert_eq!(
            fraction_for(&default_rules(), AwardPolicy::ResignationTiers, 5 * 365),
            (1, 3)
        );
    }

    #[test]
    fn the_wage_base_is_configurable() {
        let mut rules = default_rules();
        rules.wage_components = vec![WageComponent::Basic];
        let r = calculate(&rules, &input(2 * 365, TerminationType::ContractEnd));
        assert_eq!(r.award, 1_000_000);
    }

    #[test]
    fn invalid_rules_are_reported() {
        let mut rules = default_rules();
        rules.days_per_year = 100;
        rules.resignation_tiers[0].min_years = 1;
        rules.wage_components = vec![WageComponent::Basic, WageComponent::Basic];
        rules.awards.remove(&TerminationType::Death);
        let fields: Vec<_> = rules.problems().into_iter().map(|(f, _)| f).collect();
        assert_eq!(
            fields,
            vec![
                "rules.days_per_year",
                "rules.wage_components",
                "rules.resignation_tiers",
                "rules.awards"
            ]
        );
    }

    /// (field, article) of what `change` puts below the law.
    fn below(change: impl FnOnce(&mut EosRules)) -> Vec<(String, String)> {
        let mut rules = default_rules();
        change(&mut rules);
        assert_eq!(rules.problems(), vec![], "in range");
        let below = rules.below_legal_minimum();
        below.into_iter().map(|b| (b.field, b.article)).collect()
    }

    fn one(field: &str, article: &str) -> Vec<(String, String)> {
        vec![(field.to_owned(), article.to_owned())]
    }

    fn tier(min_years: i64, numerator: i64, denominator: i64, exceeding: bool) -> ResignationTier {
        ResignationTier {
            min_years,
            numerator,
            denominator,
            exceeding,
        }
    }

    /// T-0290: every floor, each broken by the smallest step.
    #[test]
    fn a_value_below_the_law_is_named_with_its_article() {
        use WageComponent::{Basic, Housing, Other};
        assert_eq!(below(|_| {}), vec![]);
        assert_eq!(below(|r| r.days_per_year = 366), one("days_per_year", "84"));
        assert_eq!(
            below(|r| r.first_rate_bp = 4_999),
            one("first_rate_bp", "84")
        );
        assert_eq!(
            below(|r| r.after_rate_bp = 9_999),
            one("after_rate_bp", "84")
        );
        assert_eq!(below(|r| r.first_years = 6), one("first_years", "84"));
        for short in [vec![Basic], vec![Basic, Housing], vec![Housing, Other]] {
            assert_eq!(
                below(|r| r.wage_components = short.clone()),
                one("wage_components", "84")
            );
            assert_eq!(
                below(|r| r.leave_wage_components = short),
                one("leave_wage_components", "111")
            );
        }
        assert_eq!(
            below(|r| r.leave_days_per_month = 31),
            one("leave_days_per_month", "111")
        );
        // Everything at once: each is named once.
        let all = below(|r| {
            r.days_per_year = 366;
            r.first_rate_bp = 0;
            r.after_rate_bp = 0;
            r.wage_components = vec![Basic];
            r.leave_wage_components = vec![Basic];
            r.leave_days_per_month = 31;
            r.resignation_tiers = vec![tier(0, 0, 1, false)];
        });
        assert_eq!(all.len(), 7);
    }

    /// q1079-5: what gives more is named, so that a correction which lowers it can be seen before it is saved.
    #[test]
    fn a_value_above_the_law_is_named() {
        let above = |change: fn(&mut EosRules)| {
            let mut rules = default_rules();
            change(&mut rules);
            rules.above_legal_minimum()
        };
        assert!(above(|_| {}).is_empty());
        assert_eq!(above(|r| r.days_per_year = 360), ["days_per_year"]);
        assert_eq!(above(|r| r.first_years = 4), ["first_years"]);
        assert_eq!(above(|r| r.first_rate_bp = 5_001), ["first_rate_bp"]);
        assert_eq!(above(|r| r.after_rate_bp = 10_001), ["after_rate_bp"]);
        assert_eq!(
            above(|r| r.leave_days_per_month = 29),
            ["leave_days_per_month"]
        );
        assert_eq!(
            above(|r| r.resignation_tiers = vec![tier(0, 1, 1, false)]),
            ["resignation_tiers"]
        );
        let full = |r: &mut EosRules| {
            for policy in r.awards.values_mut() {
                *policy = AwardPolicy::Full;
            }
        };
        assert_eq!(
            above(full),
            [
                "awards.ART_80_DISMISSAL",
                "awards.RESIGNATION",
                "awards.PROBATION"
            ]
        );
    }

    /// More than the law is the company's choice.
    #[test]
    fn a_version_that_gives_more_is_not_below_the_law() {
        use WageComponent::{Basic, Housing, Other};
        assert_eq!(below(|r| r.days_per_year = 360), vec![]);
        assert_eq!(below(|r| r.first_years = 0), vec![]);
        // No first period: its rate pays nobody.
        assert_eq!(
            below(|r| {
                r.first_years = 0;
                r.first_rate_bp = 0;
            }),
            vec![]
        );
        assert_eq!(
            below(|r| r.wage_components = vec![Other, Basic, Housing]),
            vec![]
        );
        assert_eq!(below(|r| r.leave_days_per_month = 28), vec![]);
        // Three quarters of a month for ten years is never less than 5 × ½ and then a month; for eleven years it is.
        assert_eq!(
            below(|r| {
                r.first_years = 10;
                r.first_rate_bp = 7_500;
            }),
            vec![]
        );
        assert_eq!(
            below(|r| {
                r.first_years = 11;
                r.first_rate_bp = 7_500;
            }),
            one("first_years", "84")
        );
        // q1059-4: with a year of 360 days a rate of 49.32 % pays more per day than half a month for 365 days.
        let short_year = |first_rate_bp, after_rate_bp| {
            below(|r| {
                r.days_per_year = 360;
                r.first_rate_bp = first_rate_bp;
                r.after_rate_bp = after_rate_bp;
            })
        };
        assert_eq!(short_year(4_932, 9_864), vec![]);
        assert_eq!(short_year(4_931, 9_864), one("first_rate_bp", "84"));
        assert_eq!(short_year(4_932, 9_863), one("after_rate_bp", "84"));
        // Later than 2 years of 365 days, although it is "2 years and more" in both.
        assert_eq!(
            below(|r| {
                r.days_per_year = 360;
                r.resignation_tiers[1] = tier(3, 1, 3, false);
            }),
            one("resignation_tiers", "85")
        );
    }

    /// q1059-8: both values are named at once, so that putting one right is not refused at the other.
    #[test]
    fn a_low_rate_over_too_many_years_names_both() {
        let found = below(|r| {
            r.first_years = 10;
            r.first_rate_bp = 4_000;
        });
        let both = [one("first_years", "84"), one("first_rate_bp", "84")].concat();
        assert_eq!(found, both);
        assert_eq!(
            below(|r| {
                r.first_years = 5;
                r.first_rate_bp = 4_000;
            }),
            one("first_rate_bp", "84")
        );
    }

    /// Art. 85: 0, 1/3, 2/3 and all, from 2, over 5 and from 10 years.
    #[test]
    fn a_resignation_is_never_reduced_more_than_the_law() {
        let tiers = |tiers: Vec<ResignationTier>| below(|r| r.resignation_tiers = tiers);
        let short = one("resignation_tiers", "85");
        let law = default_rules().resignation_tiers;
        // Later than the law by a day, by a year, or a smaller part.
        for (index, worse) in [
            (1, tier(2, 1, 3, true)),
            (1, tier(3, 1, 3, false)),
            (1, tier(2, 33, 100, false)),
            (2, tier(6, 2, 3, false)),
            (2, tier(5, 66, 100, true)),
            (3, tier(10, 1, 1, true)),
            (3, tier(10, 99, 100, false)),
        ] {
            let mut changed = law.clone();
            changed[index] = worse;
            assert_eq!(tiers(changed), short, "{worse:?}");
        }
        // A tier that falls back after it was enough, and a missing one.
        let mut falls = law.clone();
        falls.push(tier(20, 1, 2, false));
        assert_eq!(tiers(falls), short);
        assert_eq!(tiers(law[..3].to_vec()), short);
        // Better: two thirds at exactly 5 years, the same part written otherwise, never reduced.
        let mut better = law.clone();
        better[2].exceeding = false;
        better[1] = tier(2, 2, 6, false);
        assert_eq!(tiers(better), vec![]);
        assert_eq!(tiers(vec![tier(0, 1, 1, false)]), vec![]);
    }

    /// Only a resignation is reduced; no award only where the law gives none.
    #[test]
    fn a_reason_never_gets_a_smaller_award_than_the_law() {
        for termination in TerminationType::ALL {
            for policy in [
                AwardPolicy::Full,
                AwardPolicy::ResignationTiers,
                AwardPolicy::None,
            ] {
                let found = below(|r| {
                    r.awards.insert(termination, policy);
                });
                let allowed = policy == AwardPolicy::Full
                    || policy == termination.default_policy()
                    || termination.default_policy() == AwardPolicy::None;
                assert_eq!(found.is_empty(), allowed, "{termination:?} {policy:?}");
            }
        }
        assert_eq!(
            below(|r| {
                r.awards
                    .insert(TerminationType::Resignation, AwardPolicy::None);
            }),
            one("awards.RESIGNATION", "85")
        );
        assert_eq!(
            below(|r| {
                r.awards.insert(
                    TerminationType::Art81EmployeeExit,
                    AwardPolicy::ResignationTiers,
                );
            }),
            one("awards.ART_81_EMPLOYEE_EXIT", "81")
        );
    }

    /// The check against the arithmetic: a version it lets through never pays less than the law, for any length of
    /// service, and one it refuses does for some.
    #[test]
    fn the_floors_agree_with_what_is_paid() {
        let law = default_rules();
        let days: Vec<i64> = (0..=25 * 73).map(|n| n * 5).collect();
        // Large amounts, so that rounding to a halala hides nothing.
        let pays = |rules: &EosRules, days: i64| {
            let mut i = input(days, TerminationType::ContractEnd);
            i.wage.basic = 1_000_000_000_000;
            calculate(rules, &i).award
        };
        let years = [
            (365, 0),
            (365, 1),
            (365, 5),
            (365, 6),
            (365, 8),
            (365, 10),
            (365, 12),
            (365, 20),
        ];
        let shorter = [(360, 1), (360, 5), (360, 6), (360, 10), (360, 20)];
        for (days_per_year, first_years) in years.into_iter().chain(shorter) {
            for first_rate_bp in [0, 4_000, 4_931, 4_932, 5_000, 6_000, 7_500, 10_000, 12_000] {
                for after_rate_bp in [9_000, 9_863, 9_864, 10_000, 15_000] {
                    let rules = EosRules {
                        days_per_year,
                        first_years,
                        first_rate_bp,
                        after_rate_bp,
                        ..default_rules()
                    };
                    // Ten halalas: the two periods are rounded apart.
                    let less = days.iter().any(|d| pays(&rules, *d) + 10 < pays(&law, *d));
                    // A later rate below a month always loses in the end, after however many years.
                    let less = less || after_rate_bp * 365 < 10_000 * days_per_year;
                    assert_eq!(
                        !rules.below_legal_minimum().is_empty(),
                        less,
                        "{days_per_year} {first_years} {first_rate_bp} {after_rate_bp}"
                    );
                }
            }
        }
    }

    #[test]
    fn rules_round_trip_as_json() {
        let rules = default_rules();
        let json = serde_json::to_value(&rules).unwrap();
        assert_eq!(json["awards"]["ART_80_DISMISSAL"], "NONE");
        assert_eq!(
            json["wage_components"],
            serde_json::json!(["BASIC", "HOUSING", "OTHER"])
        );
        let back: EosRules = serde_json::from_value(json).unwrap();
        assert_eq!(back, rules);
    }

    /// T-0152 R4: the five new settlement types and their award.
    #[test]
    fn the_new_types_follow_the_law() {
        let rules = default_rules();
        for (t, award) in [
            (TerminationType::ResignationArt87, 650_000),
            (TerminationType::Art77Unlawful, 650_000),
            (TerminationType::MutualAgreement, 650_000),
            (TerminationType::Closure, 650_000),
            (TerminationType::Probation, 0),
        ] {
            assert_eq!(calculate(&rules, &input(365, t)).award, award, "{t:?}");
        }
        let probation = calculate(&rules, &input(80, TerminationType::Probation));
        assert!(probation.lines.iter().any(|l| l.code == "NO_AWARD"));
        let json = serde_json::to_value(&rules).unwrap();
        assert_eq!(json["awards"]["RESIGNATION_ART_87"], "FULL");
        assert_eq!(json["awards"]["ART_77_UNLAWFUL"], "FULL");
        assert_eq!(json["awards"]["PROBATION"], "NONE");
        for t in TerminationType::ALL {
            assert_eq!(TerminationType::from_db(t.db_value()), Some(t));
        }
    }

    /// A version stored before T-0152 names 8 types: the others get the law's policy, also when
    /// the arithmetic reads a version that was never completed (probation never pays the award).
    #[test]
    fn an_older_version_is_completed_with_the_law() {
        let mut old = default_rules();
        for t in [
            TerminationType::ResignationArt87,
            TerminationType::Art77Unlawful,
            TerminationType::Probation,
            TerminationType::MutualAgreement,
            TerminationType::Closure,
        ] {
            old.awards.remove(&t);
        }
        assert_eq!(
            calculate(&old, &input(365, TerminationType::Probation)).award,
            0
        );
        let added = old.complete_awards();
        assert_eq!(added.len(), 5);
        assert_eq!(old, default_rules());
        assert!(old.complete_awards().is_empty());
    }
}
