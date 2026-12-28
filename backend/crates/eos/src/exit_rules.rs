//! The rules of an exit case (card T-0152, rules R1, R2, R6, R7, R8; Labour Law Arts. 53–54, 74–81,
//! 84–88), pure: the 13 legal reasons and what each drives (who may end it, which notice is owed,
//! the settlement type of `eos_settlements`), the notice figures, the payment deadline, the
//! resignation dates, the input and confirmation checks and the warnings of a case.
//!
//! Every value the law leaves open (questions Q-E1..Q-E5 of the card, lawyer pages 24–28) is ONE
//! named constant below, with the product's reading: change the constant, the tests name the
//! behaviour that moves with it.

use chrono::{Duration, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::FieldProblem;
use crate::rules::TerminationType;

/// Art. 75(1): the notice an employee gives under an indefinite contract (monthly pay).
pub const EMPLOYEE_NOTICE_DAYS: i32 = 30;
/// Art. 75(1): the notice the employer gives under an indefinite contract (monthly pay).
pub const EMPLOYER_NOTICE_DAYS: i32 = 60;
/// Longest notice a case may carry (a longer one agreed in the contract).
pub const MAX_NOTICE_DAYS: i32 = 365;
/// Art. 88: the employer ended it — the dues are paid within a week of the last working day.
pub const PAY_WITHIN_DAYS_EMPLOYER_ENDED: i64 = 7;
/// Art. 88: the worker ended it — within two weeks.
pub const PAY_WITHIN_DAYS_WORKER_ENDED: i64 = 14;
/// Q-E3 (open): neither side ended it (death, fixed term, retirement, force majeure) or both did
/// (mutual agreement). Product reading: the stricter week.
pub const PAY_WITHIN_DAYS_NEITHER_ENDED: i64 = 7;
/// Q-E2 (open): the deadline runs from the LAST WORKING DAY, also when the employer released the
/// worker before the notice ended (Art. 78). Product reading: true. `false` is not built: it needs
/// the end of the notice as a separate date.
pub const DEADLINE_FROM_LAST_WORKING_DAY: bool = true;
/// Art. 79 bis: a resignation without a reply is accepted on this day after it was submitted.
pub const RESIGNATION_DEEMED_ACCEPTED_DAYS: i64 = 30;
/// Art. 79 bis: the employer may defer the acceptance by a reasoned notice, at most this long.
pub const RESIGNATION_MAX_DEFERRAL_DAYS: i64 = 60;
/// Art. 79 bis: the worker may withdraw within this many days, unless already accepted.
pub const RESIGNATION_WITHDRAWAL_DAYS: i64 = 7;
/// Q-E5 (open): with the worker's written consent (`consent_on`) the employer may let a resigning
/// worker go before his notice ends, and the missing days are no debt of the worker. Product
/// reading: true.
pub const CONSENT_RELEASES_EMPLOYEE_NOTICE: bool = true;
/// Q-E1 (open): whether the employer may set the worker's notice debt (Art. 76) off against the
/// final dues without his written consent. Product reading: it is shown (`NOTICE_OWED_BY_EMPLOYEE`)
/// and HR confirms the set-off on the settlement (slice 2); it is never deducted silently.
pub const NOTICE_DEBT_NEEDS_HR_CONFIRMATION: bool = true;
/// Art. 87: a female worker resigns within this many months of her marriage contract.
pub const ART87_MARRIAGE_MONTHS: u32 = 6;
/// Art. 87: … or within this many months of giving birth.
pub const ART87_BIRTH_MONTHS: u32 = 3;
/// Free texts.
pub const MAX_INTERNAL_REASON: usize = 200;
pub const MIN_DEFERRAL_REASON: usize = 10;
pub const MAX_DEFERRAL_REASON: usize = 500;
pub const MAX_CANCEL_NOTE: usize = 500;

/// Who ended the employment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitInitiatedBy {
    Employee,
    Employer,
    Both,
    /// Neither side (death, end of a fixed term, retirement, force majeure).
    None,
}

impl ExitInitiatedBy {
    pub const fn db_value(self) -> &'static str {
        match self {
            ExitInitiatedBy::Employee => "EMPLOYEE",
            ExitInitiatedBy::Employer => "EMPLOYER",
            ExitInitiatedBy::Both => "BOTH",
            ExitInitiatedBy::None => "NONE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [Self::Employee, Self::Employer, Self::Both, Self::None]
            .into_iter()
            .find(|v| v.db_value() == value)
    }
}

/// Who owes notice under the reason (R1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitNoticeSide {
    /// The worker gives notice (resignation): a shortfall is his debt (Art. 76).
    Employee,
    /// The employer gives notice: a shortfall is paid to the worker (Art. 76).
    Employer,
    /// As the two agreed (mutual agreement): only a notice written on the case counts.
    Agreed,
}

/// The legal reason of an exit (card table "Exit reasons").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitLegalReason {
    /// Arts. 74(3 bis), 79 bis, 85: the Art. 85 fractions.
    Resignation,
    /// Art. 87: resignation with the full award (marriage, birth, force majeure).
    ResignationFullAward,
    /// Art. 81: the worker leaves because of the employer.
    #[serde(rename = "EMPLOYEE_LEAVES_ART_81")]
    EmployeeLeavesArt81,
    /// Arts. 74(3), 75: the employer ends it with notice.
    EmployerWithNotice,
    /// Art. 77: the employer ends it without a valid reason.
    EmployerNoValidReason,
    /// Art. 80: dismissal without award.
    #[serde(rename = "DISMISSAL_ART_80")]
    DismissalArt80,
    /// Arts. 53, 54, 80(6): during probation, by either side.
    Probation,
    /// Art. 74(1).
    MutualAgreement,
    /// Art. 74(2).
    FixedTermEnd,
    /// Art. 74(4).
    Retirement,
    /// Art. 74(5).
    ForceMajeure,
    /// Art. 74(6)–(7 bis): closure, end of the activity, bankruptcy order.
    Closure,
    /// Art. 79: the dues go to the heirs.
    DeathOrIncapacity,
}

impl ExitLegalReason {
    pub const ALL: [ExitLegalReason; 13] = [
        ExitLegalReason::Resignation,
        ExitLegalReason::ResignationFullAward,
        ExitLegalReason::EmployeeLeavesArt81,
        ExitLegalReason::EmployerWithNotice,
        ExitLegalReason::EmployerNoValidReason,
        ExitLegalReason::DismissalArt80,
        ExitLegalReason::Probation,
        ExitLegalReason::MutualAgreement,
        ExitLegalReason::FixedTermEnd,
        ExitLegalReason::Retirement,
        ExitLegalReason::ForceMajeure,
        ExitLegalReason::Closure,
        ExitLegalReason::DeathOrIncapacity,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            ExitLegalReason::Resignation => "RESIGNATION",
            ExitLegalReason::ResignationFullAward => "RESIGNATION_FULL_AWARD",
            ExitLegalReason::EmployeeLeavesArt81 => "EMPLOYEE_LEAVES_ART_81",
            ExitLegalReason::EmployerWithNotice => "EMPLOYER_WITH_NOTICE",
            ExitLegalReason::EmployerNoValidReason => "EMPLOYER_NO_VALID_REASON",
            ExitLegalReason::DismissalArt80 => "DISMISSAL_ART_80",
            ExitLegalReason::Probation => "PROBATION",
            ExitLegalReason::MutualAgreement => "MUTUAL_AGREEMENT",
            ExitLegalReason::FixedTermEnd => "FIXED_TERM_END",
            ExitLegalReason::Retirement => "RETIREMENT",
            ExitLegalReason::ForceMajeure => "FORCE_MAJEURE",
            ExitLegalReason::Closure => "CLOSURE",
            ExitLegalReason::DeathOrIncapacity => "DEATH_OR_INCAPACITY",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.db_value() == value)
    }

    /// The value written to `eos_settlements.termination_type` (its award policy lives in the rules).
    pub const fn settlement_type(self) -> TerminationType {
        match self {
            ExitLegalReason::Resignation => TerminationType::Resignation,
            ExitLegalReason::ResignationFullAward => TerminationType::ResignationArt87,
            ExitLegalReason::EmployeeLeavesArt81 => TerminationType::Art81EmployeeExit,
            ExitLegalReason::EmployerWithNotice => TerminationType::EmployerTermination,
            ExitLegalReason::EmployerNoValidReason => TerminationType::Art77Unlawful,
            ExitLegalReason::DismissalArt80 => TerminationType::Art80Dismissal,
            ExitLegalReason::Probation => TerminationType::Probation,
            ExitLegalReason::MutualAgreement => TerminationType::MutualAgreement,
            ExitLegalReason::FixedTermEnd => TerminationType::ContractEnd,
            ExitLegalReason::Retirement => TerminationType::Retirement,
            ExitLegalReason::ForceMajeure => TerminationType::ForceMajeure,
            ExitLegalReason::Closure => TerminationType::Closure,
            ExitLegalReason::DeathOrIncapacity => TerminationType::Death,
        }
    }

    /// The articles of the Labour Law the reason rests on (shown with the case).
    pub const fn articles(self) -> &'static str {
        match self {
            ExitLegalReason::Resignation => "74(3 bis), 79 bis, 85",
            ExitLegalReason::ResignationFullAward => "87",
            ExitLegalReason::EmployeeLeavesArt81 => "81",
            ExitLegalReason::EmployerWithNotice => "74(3), 75",
            ExitLegalReason::EmployerNoValidReason => "77",
            ExitLegalReason::DismissalArt80 => "80",
            ExitLegalReason::Probation => "53, 54, 80(6)",
            ExitLegalReason::MutualAgreement => "74(1)",
            ExitLegalReason::FixedTermEnd => "74(2)",
            ExitLegalReason::Retirement => "74(4)",
            ExitLegalReason::ForceMajeure => "74(5)",
            ExitLegalReason::Closure => "74(6), 74(7), 74(7 bis)",
            ExitLegalReason::DeathOrIncapacity => "79",
        }
    }

    /// Who may have ended it (`initiated_by` must be one of them).
    pub const fn initiators(self) -> &'static [ExitInitiatedBy] {
        match self {
            ExitLegalReason::Resignation
            | ExitLegalReason::ResignationFullAward
            | ExitLegalReason::EmployeeLeavesArt81 => &[ExitInitiatedBy::Employee],
            ExitLegalReason::EmployerWithNotice
            | ExitLegalReason::EmployerNoValidReason
            | ExitLegalReason::DismissalArt80
            | ExitLegalReason::Closure => &[ExitInitiatedBy::Employer],
            ExitLegalReason::Probation => &[ExitInitiatedBy::Employee, ExitInitiatedBy::Employer],
            ExitLegalReason::MutualAgreement => &[ExitInitiatedBy::Both],
            ExitLegalReason::FixedTermEnd
            | ExitLegalReason::Retirement
            | ExitLegalReason::ForceMajeure
            | ExitLegalReason::DeathOrIncapacity => &[ExitInitiatedBy::None],
        }
    }

    /// Who owes notice (R1); `None` = no notice (Art. 80, Art. 81, probation, the end of a fixed
    /// term, retirement, force majeure, closure, death).
    pub const fn notice_side(self) -> Option<ExitNoticeSide> {
        match self {
            ExitLegalReason::Resignation | ExitLegalReason::ResignationFullAward => {
                Some(ExitNoticeSide::Employee)
            }
            // Q18 (open): when the employer did not give it, Art. 76 pay is owed beside Art. 77.
            ExitLegalReason::EmployerWithNotice | ExitLegalReason::EmployerNoValidReason => {
                Some(ExitNoticeSide::Employer)
            }
            ExitLegalReason::MutualAgreement => Some(ExitNoticeSide::Agreed),
            _ => None,
        }
    }

    /// A resignation (Art. 79 bis dates apply).
    pub const fn is_resignation(self) -> bool {
        matches!(
            self,
            ExitLegalReason::Resignation | ExitLegalReason::ResignationFullAward
        )
    }
}

/// The Art. 87 case of a full-award resignation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitArt87Case {
    /// Within 6 months of her marriage contract (a female worker).
    Marriage,
    /// Within 3 months of giving birth (a female worker).
    Birth,
    /// Force majeure on the worker's side.
    ForceMajeure,
}

impl ExitArt87Case {
    pub const fn db_value(self) -> &'static str {
        match self {
            ExitArt87Case::Marriage => "MARRIAGE",
            ExitArt87Case::Birth => "BIRTH",
            ExitArt87Case::ForceMajeure => "FORCE_MAJEURE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [Self::Marriage, Self::Birth, Self::ForceMajeure]
            .into_iter()
            .find(|v| v.db_value() == value)
    }

    /// Months after the event within which she may resign (none for force majeure).
    pub const fn window_months(self) -> Option<u32> {
        match self {
            ExitArt87Case::Marriage => Some(ART87_MARRIAGE_MONTHS),
            ExitArt87Case::Birth => Some(ART87_BIRTH_MONTHS),
            ExitArt87Case::ForceMajeure => None,
        }
    }
}

/// The terms of a case the rules read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitTerms {
    pub legal_reason: ExitLegalReason,
    pub initiated_by: ExitInitiatedBy,
    pub notice_date: NaiveDate,
    pub last_working_day: NaiveDate,
    /// A longer notice agreed in the contract.
    pub notice_days: Option<i32>,
    pub resignation_submitted_on: Option<NaiveDate>,
    pub deferred_until: Option<NaiveDate>,
    pub deferral_reason: Option<String>,
    pub objection_heard_on: Option<NaiveDate>,
    pub consent_on: Option<NaiveDate>,
    pub art87_case: Option<ExitArt87Case>,
    pub art87_date: Option<NaiveDate>,
}

/// What the rules know of the employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitPerson {
    pub hire_date: NaiveDate,
    pub female: bool,
    /// The contract that covers the last working day: `Some(true)` fixed term, `Some(false)` indefinite, `None`
    /// no contract covers it (read as indefinite, warning NO_CONTRACT).
    pub fixed_term: Option<bool>,
}

/// The notice of a case (R1, R2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeFigures {
    /// What the law (or the longer contract notice) requires.
    pub required: i32,
    /// `last_working_day − notice_date`: the day the notice is given is not a day of notice, so
    /// a notice on the last working day is 0 days.
    pub given: i32,
    /// `required − given`, at least 0.
    pub shortfall: i32,
    /// Who owed it; `None` = no notice under this reason or contract.
    pub owed_by: Option<ExitNoticeSide>,
}

/// The law's notice of the reason: fixed term none (R-NT-05), else 30 days from the employee,
/// 60 days from the employer, 0 by mutual agreement unless written on the case.
pub fn law_notice_days(reason: ExitLegalReason, fixed_term: bool) -> i32 {
    match reason.notice_side() {
        _ if fixed_term => 0,
        Some(ExitNoticeSide::Employee) => EMPLOYEE_NOTICE_DAYS,
        Some(ExitNoticeSide::Employer) => EMPLOYER_NOTICE_DAYS,
        Some(ExitNoticeSide::Agreed) | None => 0,
    }
}

/// R1 + R2: the notice figures of a case.
pub fn notice(terms: &ExitTerms, fixed_term: bool) -> NoticeFigures {
    let side = if fixed_term {
        None
    } else {
        terms.legal_reason.notice_side()
    };
    let law = law_notice_days(terms.legal_reason, fixed_term);
    let required = match side {
        Some(_) => terms.notice_days.map_or(law, |days| days.max(law)),
        None => 0,
    };
    // The same count for both sides: the notice runs from the day after it is given.
    let given = i32::try_from((terms.last_working_day - terms.notice_date).num_days())
        .unwrap_or(i32::MAX)
        .max(0);
    NoticeFigures {
        required,
        given,
        shortfall: (required - given).max(0),
        owed_by: side.filter(|_| required > 0),
    }
}

/// R6 (Art. 88): the day by which the dues must be paid.
pub fn due_by(initiated_by: ExitInitiatedBy, last_working_day: NaiveDate) -> NaiveDate {
    let days = match initiated_by {
        ExitInitiatedBy::Employer => PAY_WITHIN_DAYS_EMPLOYER_ENDED,
        ExitInitiatedBy::Employee => PAY_WITHIN_DAYS_WORKER_ENDED,
        ExitInitiatedBy::Both | ExitInitiatedBy::None => PAY_WITHIN_DAYS_NEITHER_ENDED,
    };
    last_working_day + Duration::days(days)
}

/// R7 (Art. 79 bis): the day a resignation without a reply counts as accepted (the deferral
/// date when the employer deferred it).
pub fn deemed_accepted_on(submitted: NaiveDate, deferred_until: Option<NaiveDate>) -> NaiveDate {
    deferred_until.unwrap_or(submitted + Duration::days(RESIGNATION_DEEMED_ACCEPTED_DAYS))
}

/// R7: the last day the worker may withdraw his resignation (unless it was accepted before).
pub fn withdrawal_open_until(submitted: NaiveDate) -> NaiveDate {
    submitted + Duration::days(RESIGNATION_WITHDRAWAL_DAYS)
}

fn chars(text: Option<&str>) -> usize {
    text.map_or(0, |t| t.trim().chars().count())
}

/// Every problem of the terms (400; empty = valid). `today` is the Saudi date.
pub fn problems(terms: &ExitTerms, person: &ExitPerson, today: NaiveDate) -> Vec<FieldProblem> {
    let mut found: Vec<FieldProblem> = Vec::new();
    let mut bad = |field: &str, code: &'static str| found.push((field.to_owned(), code));
    let reason = terms.legal_reason;
    if !reason.initiators().contains(&terms.initiated_by) {
        bad("initiated_by", "NOT_FOR_REASON");
    }
    if terms.last_working_day < terms.notice_date {
        bad("last_working_day", "BEFORE_NOTICE_DATE");
    }
    if terms.last_working_day < person.hire_date {
        bad("last_working_day", "BEFORE_HIRE_DATE");
    }
    if let Some(days) = terms.notice_days {
        let fixed = person.fixed_term.unwrap_or(false);
        if reason.notice_side().is_none() || fixed {
            bad("notice_days", "NOT_FOR_REASON");
        } else if !(0..=MAX_NOTICE_DAYS).contains(&days) {
            bad("notice_days", "OUT_OF_RANGE");
        } else if days < law_notice_days(reason, fixed) {
            bad("notice_days", "SHORTER_THAN_LAW");
        }
    }
    match (reason.is_resignation(), terms.resignation_submitted_on) {
        (true, None) => bad("resignation_submitted_on", "REQUIRED"),
        (false, Some(_)) => bad("resignation_submitted_on", "NOT_FOR_REASON"),
        // R-EOS-10: a resignation is never dated in the future.
        (true, Some(on)) if on > today => bad("resignation_submitted_on", "FUTURE_DATE"),
        _ => {}
    }
    match (
        terms.deferred_until,
        chars(terms.deferral_reason.as_deref()),
    ) {
        (None, 0) => {}
        _ if !reason.is_resignation() => bad("deferred_until", "NOT_FOR_REASON"),
        (None, _) => bad("deferred_until", "REQUIRED"),
        (Some(until), length) => {
            if length == 0 {
                bad("deferral_reason", "REQUIRED");
            } else if length < MIN_DEFERRAL_REASON {
                bad("deferral_reason", "TOO_SHORT");
            } else if length > MAX_DEFERRAL_REASON {
                bad("deferral_reason", "TOO_LONG");
            }
            if let Some(submitted) = terms.resignation_submitted_on {
                if until <= submitted {
                    bad("deferred_until", "BEFORE_SUBMISSION");
                } else if until > submitted + Duration::days(RESIGNATION_MAX_DEFERRAL_DAYS) {
                    bad("deferred_until", "DEFERRAL_TOO_LONG");
                }
            }
        }
    }
    if let Some(on) = terms.objection_heard_on {
        if reason != ExitLegalReason::DismissalArt80 {
            bad("objection_heard_on", "NOT_FOR_REASON");
        } else if on > today {
            bad("objection_heard_on", "FUTURE_DATE");
        }
    }
    if let Some(on) = terms.consent_on {
        if reason != ExitLegalReason::MutualAgreement && !reason.is_resignation() {
            bad("consent_on", "NOT_FOR_REASON");
        } else if on > today {
            bad("consent_on", "FUTURE_DATE");
        }
    }
    match (terms.art87_case, terms.art87_date) {
        (None, None) => {}
        _ if reason != ExitLegalReason::ResignationFullAward => {
            bad("art87_case", "NOT_FOR_REASON");
        }
        (None, Some(_)) => bad("art87_case", "REQUIRED"),
        (Some(_), None) => bad("art87_date", "REQUIRED"),
        (Some(case), Some(on)) => {
            if case.window_months().is_some() && !person.female {
                bad("art87_case", "NOT_FOR_GENDER");
            }
            let resigned = terms.resignation_submitted_on.unwrap_or(terms.notice_date);
            if on > today {
                bad("art87_date", "FUTURE_DATE");
            } else if let Some(months) = case.window_months() {
                let window_end = on.checked_add_months(Months::new(months)).unwrap_or(on);
                if resigned < on || resigned > window_end {
                    bad("art87_date", "OUTSIDE_WINDOW");
                }
            }
        }
    }
    found
}

/// R8 and the dates a reason needs before the case is confirmed (400; empty = may confirm).
pub fn confirm_problems(terms: &ExitTerms) -> Vec<FieldProblem> {
    let mut found: Vec<FieldProblem> = Vec::new();
    match terms.legal_reason {
        ExitLegalReason::DismissalArt80 if terms.objection_heard_on.is_none() => {
            found.push(("objection_heard_on".to_owned(), "REQUIRED"));
        }
        ExitLegalReason::MutualAgreement if terms.consent_on.is_none() => {
            found.push(("consent_on".to_owned(), "REQUIRED"));
        }
        ExitLegalReason::ResignationFullAward if terms.art87_case.is_none() => {
            found.push(("art87_case".to_owned(), "REQUIRED"));
        }
        _ => {}
    }
    found
}

/// The warnings of a case (information for HR; none blocks by itself). `open` = DRAFT or
/// IN_PROGRESS.
pub fn warnings(
    terms: &ExitTerms,
    person: &ExitPerson,
    figures: &NoticeFigures,
    open: bool,
    today: NaiveDate,
) -> Vec<&'static str> {
    let mut found = Vec::new();
    if person.fixed_term.is_none() {
        found.push("NO_CONTRACT");
    }
    if figures.owed_by.is_some() && person.fixed_term != Some(true) {
        // R1: contracts hold no "monthly pay or not" field yet; all are read as monthly pay.
        found.push("MONTHLY_PAY_ASSUMED");
    }
    if figures.owed_by == Some(ExitNoticeSide::Employer) {
        // R3 (Art. 78): one paid day a week to look for work during the employer's notice.
        found.push("JOB_SEARCH_DAY");
    }
    if figures.shortfall > 0 {
        match figures.owed_by {
            Some(ExitNoticeSide::Employer) => found.push("NOTICE_PAY_OWED"),
            Some(ExitNoticeSide::Employee)
                if CONSENT_RELEASES_EMPLOYEE_NOTICE && terms.consent_on.is_some() =>
            {
                found.push("RELEASED_BY_CONSENT");
            }
            Some(ExitNoticeSide::Employee) => found.push("NOTICE_OWED_BY_EMPLOYEE"),
            Some(ExitNoticeSide::Agreed) | None => {}
        }
    }
    if terms.legal_reason == ExitLegalReason::EmployerNoValidReason && figures.shortfall > 0 {
        // Q18 (open): Art. 76 notice pay and Art. 77 compensation on one case; HR confirms.
        found.push("NOTICE_AND_COMPENSATION_BOTH");
    }
    for (field, code) in confirm_problems(terms) {
        found.push(match (field.as_str(), code) {
            ("objection_heard_on", _) => "OBJECTION_DATE_MISSING",
            ("consent_on", _) => "CONSENT_DATE_MISSING",
            _ => "ART87_CASE_MISSING",
        });
    }
    if open && today > due_by(terms.initiated_by, terms.last_working_day) {
        found.push("PAYMENT_OVERDUE");
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn terms(reason: ExitLegalReason, initiated_by: ExitInitiatedBy) -> ExitTerms {
        ExitTerms {
            legal_reason: reason,
            initiated_by,
            // 30 days of notice: given on 31 October, the last day is 30 November.
            notice_date: date(2026, 10, 31),
            last_working_day: date(2026, 11, 30),
            notice_days: None,
            resignation_submitted_on: reason.is_resignation().then(|| date(2026, 10, 31)),
            deferred_until: None,
            deferral_reason: None,
            objection_heard_on: None,
            consent_on: None,
            art87_case: None,
            art87_date: None,
        }
    }

    fn person() -> ExitPerson {
        ExitPerson {
            hire_date: date(2020, 1, 1),
            female: false,
            fixed_term: Some(false),
        }
    }

    fn today() -> NaiveDate {
        date(2026, 12, 1)
    }

    /// The card's table, row by row: settlement type, who may end it, who owes notice.
    #[test]
    fn each_reason_maps_to_its_settlement_type_and_notice() {
        use ExitInitiatedBy as I;
        use ExitLegalReason as R;
        use ExitNoticeSide as N;
        use TerminationType as T;
        let table: [(R, T, &[I], Option<N>); 13] = [
            (
                R::Resignation,
                T::Resignation,
                &[I::Employee],
                Some(N::Employee),
            ),
            (
                R::ResignationFullAward,
                T::ResignationArt87,
                &[I::Employee],
                Some(N::Employee),
            ),
            (
                R::EmployeeLeavesArt81,
                T::Art81EmployeeExit,
                &[I::Employee],
                None,
            ),
            (
                R::EmployerWithNotice,
                T::EmployerTermination,
                &[I::Employer],
                Some(N::Employer),
            ),
            (
                R::EmployerNoValidReason,
                T::Art77Unlawful,
                &[I::Employer],
                Some(N::Employer),
            ),
            (R::DismissalArt80, T::Art80Dismissal, &[I::Employer], None),
            (
                R::Probation,
                T::Probation,
                &[I::Employee, I::Employer],
                None,
            ),
            (
                R::MutualAgreement,
                T::MutualAgreement,
                &[I::Both],
                Some(N::Agreed),
            ),
            (R::FixedTermEnd, T::ContractEnd, &[I::None], None),
            (R::Retirement, T::Retirement, &[I::None], None),
            (R::ForceMajeure, T::ForceMajeure, &[I::None], None),
            (R::Closure, T::Closure, &[I::Employer], None),
            (R::DeathOrIncapacity, T::Death, &[I::None], None),
        ];
        for (reason, settlement, initiators, side) in table {
            assert_eq!(reason.settlement_type(), settlement, "{reason:?}");
            assert_eq!(reason.initiators(), initiators, "{reason:?}");
            assert_eq!(reason.notice_side(), side, "{reason:?}");
            assert_eq!(ExitLegalReason::from_db(reason.db_value()), Some(reason));
            assert!(!reason.articles().is_empty());
        }
        // Every reason is in the table once.
        assert_eq!(ExitLegalReason::ALL.len(), 13);
    }

    /// The award each reason leads to through its settlement type (R4, default rules).
    #[test]
    fn each_reason_leads_to_the_award_of_the_law() {
        use crate::rules::{AwardPolicy, default_rules};
        let rules = default_rules();
        for reason in ExitLegalReason::ALL {
            let policy = rules.awards[&reason.settlement_type()];
            let expected = match reason {
                ExitLegalReason::Resignation => AwardPolicy::ResignationTiers,
                ExitLegalReason::DismissalArt80 | ExitLegalReason::Probation => AwardPolicy::None,
                _ => AwardPolicy::Full,
            };
            assert_eq!(policy, expected, "{reason:?}");
        }
    }

    /// R1: indefinite contract 30 days from the employee, 60 from the employer, none on a fixed
    /// term or without notice; a longer contract notice counts, a shorter one is refused.
    #[test]
    fn notice_per_reason() {
        let figures = |reason, by, fixed| notice(&terms(reason, by), fixed);
        let resign = figures(
            ExitLegalReason::Resignation,
            ExitInitiatedBy::Employee,
            false,
        );
        assert_eq!(
            (resign.required, resign.given, resign.shortfall),
            (30, 30, 0)
        );
        assert_eq!(resign.owed_by, Some(ExitNoticeSide::Employee));
        let employer = figures(
            ExitLegalReason::EmployerWithNotice,
            ExitInitiatedBy::Employer,
            false,
        );
        assert_eq!((employer.required, employer.shortfall), (60, 30));
        assert_eq!(employer.owed_by, Some(ExitNoticeSide::Employer));
        let fixed = figures(
            ExitLegalReason::Resignation,
            ExitInitiatedBy::Employee,
            true,
        );
        assert_eq!(
            (fixed.required, fixed.shortfall, fixed.owed_by),
            (0, 0, None)
        );
        for reason in [
            ExitLegalReason::DismissalArt80,
            ExitLegalReason::EmployeeLeavesArt81,
            ExitLegalReason::Probation,
            ExitLegalReason::DeathOrIncapacity,
            ExitLegalReason::Closure,
        ] {
            let by = reason.initiators()[0];
            assert_eq!(figures(reason, by, false).required, 0, "{reason:?}");
        }
        let mutual = figures(
            ExitLegalReason::MutualAgreement,
            ExitInitiatedBy::Both,
            false,
        );
        assert_eq!((mutual.required, mutual.owed_by), (0, None));
        let mut longer = terms(ExitLegalReason::Resignation, ExitInitiatedBy::Employee);
        longer.notice_days = Some(45);
        assert_eq!(notice(&longer, false).required, 45);
        assert_eq!(notice(&longer, false).shortfall, 15);
        longer.notice_days = Some(20);
        assert_eq!(
            problems(&longer, &person(), today()),
            vec![("notice_days".to_owned(), "SHORTER_THAN_LAW")]
        );
    }

    /// TC-NT-01 / TC-NT-02 (R2): the shortfall on each side and who carries it.
    #[test]
    fn shortfall_on_each_side() {
        // Employer: notice on 31 Oct, last day 10 Nov = 10 days given of 60: 50 days to pay.
        let mut employer = terms(
            ExitLegalReason::EmployerWithNotice,
            ExitInitiatedBy::Employer,
        );
        employer.last_working_day = date(2026, 11, 10);
        let figures = notice(&employer, false);
        assert_eq!((figures.given, figures.shortfall), (10, 50));
        let found = warnings(&employer, &person(), &figures, true, today());
        assert!(found.contains(&"NOTICE_PAY_OWED"));
        assert!(found.contains(&"JOB_SEARCH_DAY"));
        // Employee: resigns 31 Oct, leaves 20 Nov = 20 of 30: 10 days he owes.
        let mut employee = terms(ExitLegalReason::Resignation, ExitInitiatedBy::Employee);
        employee.last_working_day = date(2026, 11, 20);
        let figures = notice(&employee, false);
        assert_eq!(figures.shortfall, 10);
        let found = warnings(&employee, &person(), &figures, true, today());
        assert!(found.contains(&"NOTICE_OWED_BY_EMPLOYEE"));
        // Q-E5: with his written consent to leave early, no debt.
        employee.consent_on = Some(date(2026, 11, 2));
        let found = warnings(&employee, &person(), &figures, true, today());
        assert!(found.contains(&"RELEASED_BY_CONSENT"));
        assert!(!found.contains(&"NOTICE_OWED_BY_EMPLOYEE"));
        // Art. 77 without notice: both lines, HR confirms (Q18).
        let mut unlawful = terms(
            ExitLegalReason::EmployerNoValidReason,
            ExitInitiatedBy::Employer,
        );
        // Told on his last day: no day of notice, all 60 are paid (TC-NT-02).
        unlawful.last_working_day = unlawful.notice_date;
        let figures = notice(&unlawful, false);
        assert_eq!((figures.given, figures.shortfall), (0, 60));
        assert!(
            warnings(&unlawful, &person(), &figures, true, today())
                .contains(&"NOTICE_AND_COMPENSATION_BOTH")
        );
    }

    /// R2 at its edges, for both sides: no day given, exactly the required days, one day short.
    #[test]
    fn the_day_of_the_notice_is_not_a_day_of_notice() {
        for (reason, by, required) in [
            (ExitLegalReason::Resignation, ExitInitiatedBy::Employee, 30),
            (
                ExitLegalReason::EmployerWithNotice,
                ExitInitiatedBy::Employer,
                60,
            ),
        ] {
            let mut case = terms(reason, by);
            let figures_on = |case: &mut ExitTerms, days: i64| {
                case.last_working_day = case.notice_date + Duration::days(days);
                let figures = notice(case, false);
                (figures.required, figures.given, figures.shortfall)
            };
            assert_eq!(figures_on(&mut case, 0), (required, 0, required));
            assert_eq!(
                figures_on(&mut case, i64::from(required)),
                (required, required, 0)
            );
            assert_eq!(
                figures_on(&mut case, i64::from(required) - 1),
                (required, required - 1, 1)
            );
            assert_eq!(
                figures_on(&mut case, i64::from(required) + 1),
                (required, required + 1, 0)
            );
        }
    }

    /// R6 (Art. 88): a week when the employer ended it, two when the worker did, a week when
    /// neither or both did (Q-E3).
    #[test]
    fn due_date_per_side() {
        let last = date(2026, 11, 30);
        assert_eq!(due_by(ExitInitiatedBy::Employer, last), date(2026, 12, 7));
        assert_eq!(due_by(ExitInitiatedBy::Employee, last), date(2026, 12, 14));
        assert_eq!(due_by(ExitInitiatedBy::None, last), date(2026, 12, 7));
        assert_eq!(due_by(ExitInitiatedBy::Both, last), date(2026, 12, 7));
        let late = terms(ExitLegalReason::DeathOrIncapacity, ExitInitiatedBy::None);
        let figures = notice(&late, false);
        assert!(
            warnings(&late, &person(), &figures, true, date(2026, 12, 8))
                .contains(&"PAYMENT_OVERDUE")
        );
        assert!(
            !warnings(&late, &person(), &figures, true, date(2026, 12, 7))
                .contains(&"PAYMENT_OVERDUE")
        );
        assert!(
            !warnings(&late, &person(), &figures, false, date(2027, 1, 1))
                .contains(&"PAYMENT_OVERDUE")
        );
    }

    /// R7 (Art. 79 bis): accepted on day 30, deferred at most 60 days with a reason, withdrawn
    /// within 7 days, never dated in the future.
    #[test]
    fn resignation_dates() {
        let submitted = date(2026, 11, 1);
        assert_eq!(deemed_accepted_on(submitted, None), date(2026, 12, 1));
        assert_eq!(
            deemed_accepted_on(submitted, Some(date(2026, 12, 20))),
            date(2026, 12, 20)
        );
        assert_eq!(withdrawal_open_until(submitted), date(2026, 11, 8));
        let mut t = terms(ExitLegalReason::Resignation, ExitInitiatedBy::Employee);
        t.resignation_submitted_on = Some(submitted);
        t.deferred_until = Some(submitted + Duration::days(60));
        t.deferral_reason = Some("Synthetic handover of the project".to_owned());
        assert!(problems(&t, &person(), today()).is_empty());
        t.deferred_until = Some(submitted + Duration::days(61));
        assert_eq!(
            problems(&t, &person(), today()),
            vec![("deferred_until".to_owned(), "DEFERRAL_TOO_LONG")]
        );
        t.deferral_reason = None;
        assert_eq!(
            problems(&t, &person(), today()),
            vec![
                ("deferral_reason".to_owned(), "REQUIRED"),
                ("deferred_until".to_owned(), "DEFERRAL_TOO_LONG")
            ]
        );
        let mut future = terms(ExitLegalReason::Resignation, ExitInitiatedBy::Employee);
        future.resignation_submitted_on = Some(today() + Duration::days(1));
        assert_eq!(
            problems(&future, &person(), today()),
            vec![("resignation_submitted_on".to_owned(), "FUTURE_DATE")]
        );
        let mut missing = terms(ExitLegalReason::Resignation, ExitInitiatedBy::Employee);
        missing.resignation_submitted_on = None;
        assert_eq!(
            problems(&missing, &person(), today()),
            vec![("resignation_submitted_on".to_owned(), "REQUIRED")]
        );
    }

    /// R8 and the other dates a reason needs before it is confirmed.
    #[test]
    fn confirmation_needs_the_dates_of_the_reason() {
        let mut art80 = terms(ExitLegalReason::DismissalArt80, ExitInitiatedBy::Employer);
        assert_eq!(
            confirm_problems(&art80),
            vec![("objection_heard_on".to_owned(), "REQUIRED")]
        );
        let figures = notice(&art80, false);
        assert!(
            warnings(&art80, &person(), &figures, true, today())
                .contains(&"OBJECTION_DATE_MISSING")
        );
        art80.objection_heard_on = Some(date(2026, 10, 30));
        assert!(confirm_problems(&art80).is_empty());
        let mutual = terms(ExitLegalReason::MutualAgreement, ExitInitiatedBy::Both);
        assert_eq!(
            confirm_problems(&mutual),
            vec![("consent_on".to_owned(), "REQUIRED")]
        );
        let full = terms(
            ExitLegalReason::ResignationFullAward,
            ExitInitiatedBy::Employee,
        );
        assert_eq!(
            confirm_problems(&full),
            vec![("art87_case".to_owned(), "REQUIRED")]
        );
    }

    #[test]
    fn the_inputs_fit_the_reason() {
        let mut t = terms(ExitLegalReason::DismissalArt80, ExitInitiatedBy::Employee);
        t.consent_on = Some(date(2026, 11, 1));
        t.objection_heard_on = Some(today() + Duration::days(1));
        t.last_working_day = date(2026, 10, 1);
        assert_eq!(
            problems(&t, &person(), today()),
            vec![
                ("initiated_by".to_owned(), "NOT_FOR_REASON"),
                ("last_working_day".to_owned(), "BEFORE_NOTICE_DATE"),
                ("objection_heard_on".to_owned(), "FUTURE_DATE"),
                ("consent_on".to_owned(), "NOT_FOR_REASON"),
            ]
        );
        let mut probation = terms(ExitLegalReason::Probation, ExitInitiatedBy::Employer);
        assert!(problems(&probation, &person(), today()).is_empty());
        probation.initiated_by = ExitInitiatedBy::Employee;
        assert!(problems(&probation, &person(), today()).is_empty());
        probation.notice_days = Some(10);
        assert_eq!(
            problems(&probation, &person(), today()),
            vec![("notice_days".to_owned(), "NOT_FOR_REASON")]
        );
    }

    /// Art. 87: marriage within 6 months, birth within 3, only for a female worker.
    #[test]
    fn article_87_windows() {
        let female = ExitPerson {
            female: true,
            ..person()
        };
        let mut t = terms(
            ExitLegalReason::ResignationFullAward,
            ExitInitiatedBy::Employee,
        );
        t.art87_case = Some(ExitArt87Case::Marriage);
        t.art87_date = Some(date(2026, 5, 1));
        assert!(problems(&t, &female, today()).is_empty());
        assert_eq!(
            problems(&t, &person(), today()),
            vec![("art87_case".to_owned(), "NOT_FOR_GENDER")]
        );
        t.art87_case = Some(ExitArt87Case::Birth);
        assert_eq!(
            problems(&t, &female, today()),
            vec![("art87_date".to_owned(), "OUTSIDE_WINDOW")]
        );
        t.art87_date = Some(date(2026, 8, 1));
        assert!(problems(&t, &female, today()).is_empty());
        t.art87_case = Some(ExitArt87Case::ForceMajeure);
        t.art87_date = Some(date(2020, 1, 1));
        assert!(problems(&t, &person(), today()).is_empty());
        t.art87_date = None;
        assert_eq!(
            problems(&t, &person(), today()),
            vec![("art87_date".to_owned(), "REQUIRED")]
        );
        let mut other = terms(ExitLegalReason::Resignation, ExitInitiatedBy::Employee);
        other.art87_case = Some(ExitArt87Case::Birth);
        other.art87_date = Some(date(2026, 10, 1));
        assert_eq!(
            problems(&other, &female, today()),
            vec![("art87_case".to_owned(), "NOT_FOR_REASON")]
        );
    }

    /// The open questions keep their product reading until counsel answers.
    #[test]
    fn the_open_questions_keep_the_product_reading() {
        const {
            assert!(PAY_WITHIN_DAYS_NEITHER_ENDED == 7);
            assert!(DEADLINE_FROM_LAST_WORKING_DAY);
            assert!(CONSENT_RELEASES_EMPLOYEE_NOTICE);
            assert!(NOTICE_DEBT_NEEDS_HR_CONFIRMATION);
        }
    }
}
