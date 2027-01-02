//! Paid and unpaid days of one payslip (card T-0198d), read from what the calculation stored: its
//! lines, `employed_days` and [`Employment`]. Nothing is calculated again and no rule lives here; the
//! amounts are those of the payslip lines, so a locked payslip keeps them.
//!
//! Two bases are in force (decision D2 of T-0121) and both show here: a part month is paid by the
//! days of the calendar month, while a day of absence, leave or a manual difference is worth 1/30 of
//! the monthly wage. So in a month of 31 days the amounts do not follow from the day counts alone.

use chrono::Datelike;
use kernel::{CivilDate, Money};
use serde::{Deserialize, Serialize};

use crate::calc::{
    DAY_X100, DayBasis, DayPrice, DaysOfThirty, LineKind, LineUnit, PayLine, SICK_LEAVE_REDUCED,
    WHOLE_DAY_BP, WORK_DAYS_ADDED, WORK_DAYS_DEDUCTED, is_joiner_difference, is_salary_change,
    mul_div,
};
use crate::item_base::MISSING_PUNCH;

/// The employment inside the month and the full wage, as the calculation used them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Employment {
    /// First day of the month inside the employment.
    pub first_day: CivilDate,
    /// Last day of the month inside the employment.
    pub last_day: CivilDate,
    /// Every fixed component of a full month, in halalas; 0 without a contract.
    pub monthly_wage: i64,
    /// Halalas: the monthly wage a day or a minute taken off this month is priced from, when it is not `monthly_wage`: in a month worked in
    /// part in which the formula of an allowance pays less for a day than in a full month (T-0280), and in a month whose pay
    /// changed inside it, where the days taken off are laid on the days of the lower pay first and this is their average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days_wage: Option<i64>,
    /// Only for a month worked in part in a run whose proration is DAYS_BEFORE_JOINING (T-0278 S7): the month counted as
    /// 30 days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days_of_thirty: Option<DaysOfThirty>,
}

impl Employment {
    /// The monthly wage that days and minutes taken off this month are priced from.
    pub(crate) fn wage_of_days(&self) -> i64 {
        self.days_wage.unwrap_or(self.monthly_wage)
    }
}

/// Why days of the month are not paid, or not paid in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UnpaidReason {
    /// Days before the employee joined in this month.
    Joined,
    /// Days after the employee left in this month.
    Left,
    /// Days outside the employment of a payslip calculated before T-0198d, which did not keep whether
    /// the employee joined or left.
    NotEmployed,
    /// No contract covers the month: the payslip pays nothing.
    NoContract,
    Absence,
    /// Days with a missing punch that were settled as not worked (T-0280).
    MissingPunch,
    UnpaidLeave,
    /// Sick days below full pay (Art. 117), one entry per tier.
    SickLeave,
}

/// Days not paid, or not paid in full, for one reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UnpaidDays {
    pub reason: UnpaidReason,
    /// Whole days; see `days_x100`.
    pub days: i64,
    /// T-0253 S2: the days in hundredths when they are not whole days (50 = half a day of unpaid leave, or the
    /// other half of a half-day leave he did not come for); `days` is then rounded down. Not sent for whole days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days_x100: Option<i64>,
    /// The share of each day that is not paid, in basis points: 10000 = the whole day, 2500 = a sick
    /// day paid at 75 %.
    pub unpaid_bp: i32,
    /// What these days took from the pay, ≥ 0. Null: not known (no contract, or a payslip calculated
    /// before T-0198d for days outside the employment).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
}

/// The days of one employee in a run and what they moved (T-0198d).
/// `days_paid = days_in_month − days_not_paid + days_added − days_deducted`, with 30 for `days_in_month` when
/// `month_counted_as` is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkDays {
    /// Calendar days of the month.
    pub days_in_month: i64,
    /// Only for a month worked in part in a run whose proration is DAYS_BEFORE_JOINING (T-0278 S7): 30, the days the
    /// month is counted as. The days paid and the days of JOINED and LEFT are then of these 30, not of the calendar: who
    /// joins on the 16th of a month of 31 days has 15 paid days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month_counted_as: Option<i64>,
    /// What a day taken off (absence, leave, days taken off by hand) divides the monthly wage by, at least 30. The
    /// amounts of days outside the employment (JOINED, LEFT) do not use it: they are what the proration of the run leaves out
    /// of the month.
    pub day_divisor: i64,
    /// What a day added divides the monthly wage by (T-0286): the days the company divides its months by, at most 30, where
    /// `day_divisor` is at least 30. Below 30, the law lowers what a day taken off would cost by the same number. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub day_divisor_added: i64,
    /// Days paid, the manual differences included. A sick day paid in part counts as paid. More than
    /// the month or below zero when the manual differences say so. With half a day not paid (`days_not_paid_x100`)
    /// the half is paid: this figure then counts that day as paid.
    pub days_paid: i64,
    /// Days of `unpaid` that are not paid at all. Whole days; see `days_not_paid_x100`.
    pub days_not_paid: i64,
    /// T-0253 S2: the days not paid in hundredths when a half-day leave made them not whole days (150 = a day and
    /// a half); `days_not_paid` is then rounded down. Not sent for whole days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days_not_paid_x100: Option<i64>,
    /// Empty when every day of the month is paid in full.
    pub unpaid: Vec<UnpaidDays>,
    /// Days HR added by hand (entries with `days`), as counted by the last calculation.
    pub days_added: i64,
    pub days_added_amount: Money,
    /// Days HR took off by hand.
    pub days_deducted: i64,
    pub days_deducted_amount: Money,
}

/// `contract` = the payslip has one (no warning NO_CONTRACT).
pub fn work_days(
    days_in_period: i32,
    employed_days: i32,
    contract: bool,
    lines: &[PayLine],
    employment: Option<&Employment>,
    day_basis: DayBasis,
) -> WorkDays {
    let days_in_month = i64::from(days_in_period);
    let price = DayPrice {
        day_basis,
        days_in_month,
    };
    let employed = i64::from(employed_days);
    let of_thirty = employment.and_then(|e| e.days_of_thirty);
    let month_counted_as = of_thirty.map(|d| d.paid + d.before_joining + d.after_leaving);
    let mut unpaid = outside(days_in_month, employed, contract, lines, employment);
    if !contract && employed > 0 {
        unpaid.push(UnpaidDays {
            reason: UnpaidReason::NoContract,
            days: employed,
            days_x100: None,
            unpaid_bp: WHOLE_DAY_BP,
            amount: None,
        });
    }
    unpaid.extend(lines.iter().filter_map(of_line));
    // In hundredths: half a day of unpaid leave or absence counts as it is.
    let not_paid_x100: i64 = unpaid
        .iter()
        .filter(|u| u.unpaid_bp == WHOLE_DAY_BP)
        .map(|u| u.days_x100.unwrap_or(u.days * DAY_X100))
        .sum();
    let days_not_paid = not_paid_x100 / DAY_X100;
    let (days_added, days_added_amount) = manual(lines, WORK_DAYS_ADDED);
    let (days_deducted, days_deducted_amount) = manual(lines, WORK_DAYS_DEDUCTED);
    WorkDays {
        days_in_month,
        month_counted_as,
        day_divisor: price.taken_off(),
        day_divisor_added: price.added(),
        days_paid: month_counted_as.unwrap_or(days_in_month) - days_not_paid + days_added
            - days_deducted,
        days_not_paid,
        days_not_paid_x100: (not_paid_x100 % DAY_X100 != 0).then_some(not_paid_x100),
        unpaid,
        days_added,
        days_added_amount,
        days_deducted,
        days_deducted_amount,
    }
}

/// The days before the first and after the last day of the employment. One proration covers both, so
/// an employee who joined and left in one month has its amount shared by the days; when the payslip has the days before
/// joining on lines of their own, those lines are their amount.
fn outside(
    days_in_month: i64,
    employed: i64,
    contract: bool,
    lines: &[PayLine],
    employment: Option<&Employment>,
) -> Vec<UnpaidDays> {
    let days = days_in_month - employed;
    if days <= 0 {
        return Vec::new();
    }
    let entry = |reason, days, amount: Option<i64>| UnpaidDays {
        reason,
        days,
        days_x100: None,
        unpaid_bp: WHOLE_DAY_BP,
        amount: amount.map(Money::from_halalas),
    };
    let Some(employment) = employment else {
        return vec![entry(UnpaidReason::NotEmployed, days, None)];
    };
    // Among the earnings only the fixed components are counted in days, beside the manual days. The lines of the days
    // before joining are below zero, so the sum is what is paid.
    let fixed: i64 = lines
        .iter()
        .filter(|l| {
            l.kind == LineKind::Earning
                && l.unit == Some(LineUnit::Days)
                && l.code != WORK_DAYS_ADDED
                // The days before a salary change are paid days (T-0280 S7).
                && !is_salary_change(&l.code)
        })
        .map(|l| l.amount)
        .sum();
    let lost = contract.then(|| (employment.monthly_wage - fixed).max(0));
    let (before, after) = match employment.days_of_thirty {
        Some(of_thirty) => (of_thirty.before_joining, of_thirty.after_leaving),
        None => {
            let before = i64::from(employment.first_day.as_naive().day0()).min(days);
            (before, days - before)
        }
    };
    let own: i64 = lines
        .iter()
        .filter(|l| is_joiner_difference(&l.code))
        .map(|l| -l.amount)
        .sum();
    let joined = lost.map(|lost| match own {
        0 => mul_div(
            i128::from(lost),
            i128::from(before),
            i128::from(before + after),
        ),
        own => own,
    });
    let left = lost.zip(joined).map(|(lost, joined)| lost - joined);
    [
        entry(UnpaidReason::Joined, before, joined),
        entry(UnpaidReason::Left, after, left),
    ]
    .into_iter()
    .filter(|u| u.days > 0)
    .collect()
}

fn of_line(line: &PayLine) -> Option<UnpaidDays> {
    let (reason, unpaid_bp) = match line.code.as_str() {
        "ABSENCE" => (UnpaidReason::Absence, WHOLE_DAY_BP),
        MISSING_PUNCH => (UnpaidReason::MissingPunch, WHOLE_DAY_BP),
        "UNPAID_LEAVE" => (UnpaidReason::UnpaidLeave, WHOLE_DAY_BP),
        SICK_LEAVE_REDUCED => (
            UnpaidReason::SickLeave,
            line.rate_bp.unwrap_or(WHOLE_DAY_BP),
        ),
        _ => return None,
    };
    // Counted in days by the calculation; an old free entry with such a code is not.
    let days = line
        .quantity
        .filter(|_| line.unit == Some(LineUnit::Days))?;
    Some(UnpaidDays {
        reason,
        days,
        days_x100: line.quantity_x100,
        unpaid_bp,
        amount: Some(Money::from_halalas(line.amount)),
    })
}

fn manual(lines: &[PayLine], code: &str) -> (i64, Money) {
    let (days, amount) = lines
        .iter()
        .filter(|l| l.code == code && l.unit == Some(LineUnit::Days))
        .fold((0, 0), |(days, amount), l| {
            (days + l.quantity.unwrap_or(0), amount + l.amount)
        });
    (days, Money::from_halalas(amount))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{EmployeeMonth, LateRule, SickReduction, calculate};

    /// 13 000 SAR a month of 31 days.
    fn month(employed_days: i64) -> EmployeeMonth {
        EmployeeMonth {
            days_in_period: 31,
            employed_days,
            days_before_joining: 0,
            paid_leave_x100: 0,
            earlier_pay: Vec::new(),
            days_before: Vec::new(),
            basic: 1_000_000,
            housing: 250_000,
            other: 50_000,
            recurring: vec![],
            by_formula: Default::default(),
            bases: Default::default(),
            days_wage: None,
            weekly_hours: 48,
            work_days_per_week: 6,
            policy_hours: None,
            absent_days: 0,
            not_worked_days: 0,
            late_minutes: 0,
            unpaid_leave_days: 0,
            days_x100: None,
            sick_reduced: vec![],
            overtime_minutes: 0,
            days_added: 0,
            days_deducted: 0,
            additions: vec![],
            deductions: vec![],
            gosi: None,
            late_rule: LateRule::default(),
            overtime_day: Default::default(),
            overtime_premium_bp: crate::calc::LEGAL_OVERTIME_PREMIUM_BP,
            minutes: Default::default(),
            rules: Default::default(),
            within_the_salary: false,
        }
    }

    fn employment(first: u32, last: u32) -> Employment {
        Employment {
            first_day: CivilDate::from_ymd(2026, 12, first).unwrap(),
            last_day: CivilDate::from_ymd(2026, 12, last).unwrap(),
            monthly_wage: 1_300_000,
            days_wage: None,
            days_of_thirty: None,
        }
    }

    fn of(month: &EmployeeMonth, employment: Option<&Employment>) -> WorkDays {
        let employed = i32::try_from(month.employed_days).unwrap();
        work_days(
            31,
            employed,
            true,
            &calculate(month).lines,
            employment,
            month.rules.day_basis,
        )
    }

    fn reasons(days: &WorkDays) -> Vec<(UnpaidReason, i64, Option<i64>)> {
        days.unpaid
            .iter()
            .map(|u| (u.reason, u.days, u.amount.map(Money::halalas)))
            .collect()
    }

    #[test]
    fn a_full_month_has_no_reason() {
        let days = of(&month(31), Some(&employment(1, 31)));
        assert_eq!((days.days_in_month, days.days_paid), (31, 31));
        assert_eq!((days.days_not_paid, days.day_divisor), (0, 30));
        assert!(days.unpaid.is_empty());
    }

    #[test]
    fn every_reason_has_its_days_and_the_amount_of_the_payslip() {
        let mut input = month(31);
        input.absent_days = 2;
        input.unpaid_leave_days = 3;
        input.sick_reduced = vec![
            SickReduction {
                days: 4,
                deducted_bp: 2_500,
            },
            SickReduction {
                days: 1,
                deducted_bp: 10_000,
            },
        ];
        input.days_added = 2;
        input.days_deducted = 1;
        let result = calculate(&input);
        let days = of(&input, Some(&employment(1, 31)));
        // 1 300 000 / 30 a day.
        assert_eq!(
            reasons(&days),
            [
                (UnpaidReason::Absence, 2, Some(86_667)),
                (UnpaidReason::UnpaidLeave, 3, Some(130_000)),
                (UnpaidReason::SickLeave, 4, Some(43_333)),
                (UnpaidReason::SickLeave, 1, Some(43_333)),
            ]
        );
        assert_eq!(days.unpaid[2].unpaid_bp, 2_500);
        // The four days at 75 % are paid days.
        assert_eq!(days.days_not_paid, 6);
        assert_eq!(days.days_paid, 31 - 6 + 2 - 1);
        assert_eq!(days.days_added_amount.halalas(), 86_667);
        assert_eq!(days.days_deducted_amount.halalas(), 43_333);
        // Nothing but these days moved the pay.
        assert_eq!(
            1_300_000 - result.net,
            86_667 + 130_000 + 43_333 + 43_333 - 86_667 + 43_333
        );
    }

    /// T-0253 S2: half a day keeps its half in the reasons and in the total.
    #[test]
    fn half_a_day_not_paid_is_told_in_hundredths() {
        // Unpaid leave 1.5 days and the absent half of a leave day: 1 300 000 x 150 / 3000 = 65 000 and
        // 1 300 000 x 50 / 3000 = 21 667.
        let mut input = month(31);
        input.set_days_x100(50, 150);
        let days = of(&input, Some(&employment(1, 31)));
        assert_eq!(
            reasons(&days),
            [
                (UnpaidReason::Absence, 0, Some(21_667)),
                (UnpaidReason::UnpaidLeave, 1, Some(65_000)),
            ]
        );
        assert_eq!(days.unpaid[0].days_x100, Some(50));
        assert_eq!(days.unpaid[1].days_x100, Some(150));
        // 0.5 + 1.5 = two days not paid: whole again, so no hundredths on the total.
        assert_eq!((days.days_not_paid, days.days_not_paid_x100), (2, None));
        assert_eq!(days.days_paid, 29);

        // Half a day alone: 0 whole days not paid, 50 hundredths; the day counts as paid.
        let mut input = month(31);
        input.set_days_x100(0, 50);
        let days = of(&input, Some(&employment(1, 31)));
        assert_eq!((days.days_not_paid, days.days_not_paid_x100), (0, Some(50)));
        assert_eq!(days.days_paid, 31);
        let sent = serde_json::to_value(&days).unwrap();
        assert_eq!(sent["days_not_paid_x100"], 50);
        assert_eq!(sent["unpaid"][0]["days_x100"], 50);

        // Whole days are sent exactly as before: no new field.
        let mut input = month(31);
        input.unpaid_leave_days = 2;
        let sent = serde_json::to_value(of(&input, Some(&employment(1, 31)))).unwrap();
        assert!(sent.get("days_not_paid_x100").is_none());
        assert!(sent["unpaid"][0].get("days_x100").is_none());
    }

    #[test]
    fn joining_and_leaving_share_what_the_part_month_costs() {
        let lost = 1_300_000 - calculate(&month(10)).gross;
        let joined = of(&month(10), Some(&employment(22, 31)));
        assert_eq!(reasons(&joined), [(UnpaidReason::Joined, 21, Some(lost))]);
        assert_eq!(joined.days_paid, 10);
        let left = of(&month(10), Some(&employment(1, 10)));
        assert_eq!(reasons(&left), [(UnpaidReason::Left, 21, Some(lost))]);

        let both = reasons(&of(&month(10), Some(&employment(8, 17))));
        assert_eq!((both[0].0, both[0].1), (UnpaidReason::Joined, 7));
        assert_eq!((both[1].0, both[1].1), (UnpaidReason::Left, 14));
        assert_eq!(both[0].2.unwrap() + both[1].2.unwrap(), lost);
        assert!(both[0].2 < both[1].2);

        // Days added by hand are no part of the fixed pay.
        let mut added = month(10);
        added.days_added = 3;
        let added = of(&added, Some(&employment(22, 31)));
        assert_eq!(reasons(&added), reasons(&joined));
        assert_eq!(added.days_paid, 13);

        // A payslip from before: the days are known, the reason and the amount are not.
        assert_eq!(
            reasons(&of(&month(10), None)),
            [(UnpaidReason::NotEmployed, 21, None)]
        );
    }

    #[test]
    fn without_a_contract_no_day_is_paid() {
        let days = work_days(
            31,
            20,
            false,
            &[],
            Some(&employment(1, 20)),
            DayBasis::Days30,
        );
        assert_eq!(
            reasons(&days),
            [
                (UnpaidReason::Left, 11, None),
                (UnpaidReason::NoContract, 20, None)
            ]
        );
        assert_eq!(days.days_paid, 0);
    }

    /// T-0278 S7: the days before joining and what they took, from the lines when the payslip has them.
    #[test]
    fn a_joiner_has_the_same_days_and_amounts_whichever_way_they_are_shown() {
        use crate::calc::{DayRules, JoinerDifference, Proration};
        let person = |first: u32, last: u32, proration, joiner_difference| {
            let mut input = month(i64::from(last - first) + 1);
            input.days_before_joining = i64::from(first) - 1;
            input.rules = DayRules {
                proration,
                joiner_difference,
                ..DayRules::default()
            };
            input.absent_days = 1;
            let employment = Employment {
                days_of_thirty: input.days_of_thirty(),
                ..employment(first, last)
            };
            of(&input, Some(&employment))
        };
        let shown = [JoinerDifference::InPay, JoinerDifference::OwnLines];
        for difference in shown {
            let days = person(16, 31, Proration::CalendarDays, difference);
            assert_eq!((days.days_paid, days.month_counted_as), (15, None));
            assert_eq!(
                reasons(&days),
                [
                    // 1 300 000 less 516 129 + 129 032 + 25 806
                    (UnpaidReason::Joined, 15, Some(629_033)),
                    (UnpaidReason::Absence, 1, Some(43_333)),
                ]
            );
            // Counted as 30 he would have 15 of 30 days, less than 16 of 31: the days of the calendar stand (T-0286).
            assert_eq!(
                person(16, 31, Proration::DaysBeforeJoining, difference),
                days
            );
            // Joined on the 8th, left on the 17th: 10 paid, 7 before, 13 after.
            let days = person(8, 17, Proration::DaysBeforeJoining, difference);
            let days: Vec<_> = reasons(&days).into_iter().map(|r| (r.0, r.1)).collect();
            assert_eq!(
                days[..2],
                [(UnpaidReason::Joined, 7), (UnpaidReason::Left, 13)]
            );
        }
    }
}
