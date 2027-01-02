//! The example line of an attendance item (T-0280 S3q): what some days or hours cost with the base somebody is writing, for an employee
//! with the amounts typed into the form. The calculation of the runs works it out ([`crate::calc::calculate`]; a day of a
//! penalty as `discipline` prices it), so the example never says anything else than a payslip would. Nobody's salary is read and
//! nothing is stored.
//!
//! The sample month: 30 days, all of them worked, 48 hours in 6 days a week, no hour policy, the day rules of the company; sick
//! days are of the tier paid at 75 %. The typed amounts are what each allowance pays, so its own formula is not asked.

use std::collections::{BTreeMap, BTreeSet};

use kernel::{AppError, FieldError, Money};
use serde::{Deserialize, Serialize};

use crate::calc::{
    AttendanceMinutes, DayRules, EARLY_LEAVE, EmployeeMonth, HOUSING, LEGAL_OVERTIME_PREMIUM_BP,
    LateRule, MinuteDays, SHORT_HOURS, SICK_LEAVE_REDUCED, SickReduction, calculate,
};
use crate::components::MAX_AMOUNT;
use crate::field_error;
use crate::formula::Part;
use crate::item_base::{ABSENCE, LATE, MISSING_PUNCH, OVERTIME, PENALTY, UNPAID_LEAVE};
use crate::item_rules::RunRules;
use crate::item_settings::Names;

/// The days of the sample month, and the most days of an example: one more would take more than he earns.
const MONTH_DAYS: i32 = 30;
/// The most hours of an example.
const MOST_HOURS: i32 = 31;
/// The other allowances of the contract, as a line.
const OTHER: &str = "OTHER";
/// A sick day paid at 75 % (Art. 117).
const SICK_TIER_BP: i32 = 2_500;

/// The employee of the example. His full wage is the sum of the amounts.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AttendanceItemSample {
    pub basic_salary: Money,
    /// His allowances, each code once: HOUSING (not while it is switched off) and OTHER of the contract, and allowances in use. At
    /// most 50.
    #[serde(default)]
    pub items: Vec<AttendanceItemSampleAmount>,
    /// Days, at most 30; for LATE, EARLY_LEAVE, SHORT_HOURS and OVERTIME hours, at most 31.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 31))]
    pub quantity: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AttendanceItemSampleAmount {
    pub code: String,
    /// For a full month.
    pub amount: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = AttendanceItemExampleUnit))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExampleUnit {
    Days,
    Hours,
}

/// What the line of the sample employee would be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceItemExample {
    pub quantity: i32,
    pub unit: ExampleUnit,
    /// Taken off; of OVERTIME paid.
    pub amount: Money,
    /// The law changed what the base gives: a deduction was lowered to the full wage, overtime raised to its floor.
    pub limited: bool,
}

const MOST_ITEMS: usize = 50;

/// Hours are written for it, not days.
fn in_hours(code: &str) -> bool {
    [LATE, EARLY_LEAVE, SHORT_HOURS, OVERTIME].contains(&code)
}

impl AttendanceItemSample {
    /// `code`: the item the example is of. `in_use`: the allowances somebody can have.
    pub(crate) fn problems(&self, code: &str, in_use: &BTreeMap<String, bool>) -> Vec<FieldError> {
        let most = if in_hours(code) {
            MOST_HOURS
        } else {
            MONTH_DAYS
        };
        let mut problems = Vec::new();
        let in_range = |amount: Money| (0..=MAX_AMOUNT).contains(&amount.halalas());
        if !in_range(self.basic_salary) {
            problems.push(field_error("sample.basic_salary", "OUT_OF_RANGE"));
        }
        if !(1..=most).contains(&self.quantity) {
            problems.push(field_error("sample.quantity", "OUT_OF_RANGE"));
        }
        if self.items.len() > MOST_ITEMS {
            problems.push(field_error("sample.items", "TOO_MANY"));
            return problems;
        }
        let mut seen = BTreeSet::new();
        for (index, item) in self.items.iter().enumerate() {
            let code = item.code.as_str();
            if !seen.insert(code) {
                problems.push(field_error(
                    format!("sample.items[{index}].code"),
                    "REPEATED",
                ));
            } else if in_use.get(code) != Some(&true) {
                problems.push(field_error(
                    format!("sample.items[{index}].code"),
                    "INVALID_VALUE",
                ));
            }
            if !in_range(item.amount) {
                problems.push(field_error(
                    format!("sample.items[{index}].amount"),
                    "OUT_OF_RANGE",
                ));
            }
        }
        problems
    }

    fn month(&self, code: &str, rules: DayRules) -> EmployeeMonth {
        let of = |wanted: &str| {
            let found = self.items.iter().find(|item| item.code == wanted);
            found.map_or(0, |item| item.amount.halalas())
        };
        let recurring = self
            .items
            .iter()
            .filter(|item| ![HOUSING, OTHER].contains(&item.code.as_str()))
            .map(|item| (item.code.clone(), item.amount.halalas()))
            .collect();
        let quantity = i64::from(self.quantity);
        let days = |own: &str| if code == own { quantity } else { 0 };
        let minutes = |own: &str| days(own) * 60;
        let sick = SickReduction {
            days: quantity,
            deducted_bp: SICK_TIER_BP,
        };
        EmployeeMonth {
            days_in_period: i64::from(MONTH_DAYS),
            employed_days: i64::from(MONTH_DAYS),
            days_before_joining: 0,
            paid_leave_x100: 0,
            earlier_pay: Vec::new(),
            days_before: Vec::new(),
            basic: self.basic_salary.halalas(),
            housing: of(HOUSING),
            other: of(OTHER),
            recurring,
            by_formula: BTreeMap::new(),
            bases: BTreeMap::new(),
            days_wage: None,
            weekly_hours: 48,
            work_days_per_week: 6,
            policy_hours: None,
            absent_days: days(ABSENCE),
            not_worked_days: days(MISSING_PUNCH),
            late_minutes: minutes(LATE),
            unpaid_leave_days: days(UNPAID_LEAVE),
            days_x100: None,
            sick_reduced: (code == SICK_LEAVE_REDUCED)
                .then_some(sick)
                .into_iter()
                .collect(),
            overtime_minutes: minutes(OVERTIME),
            days_added: 0,
            days_deducted: 0,
            additions: Vec::new(),
            deductions: Vec::new(),
            gosi: None,
            late_rule: LateRule {
                by_minute: true,
                allowance_minutes: 0,
            },
            overtime_day: Default::default(),
            overtime_premium_bp: LEGAL_OVERTIME_PREMIUM_BP,
            minutes: AttendanceMinutes {
                early_leave: minutes(EARLY_LEAVE),
                short: minutes(SHORT_HOURS),
                // All the hours of the sample on one day.
                days: MinuteDays {
                    late: 1,
                    early_leave: 1,
                    short: 1,
                },
            },
            rules,
            within_the_salary: false,
        }
    }

    /// The line of `code` with its `whole` formula. None when the base cannot be worked out for the sample.
    pub(crate) fn example(
        &self,
        code: &str,
        whole: Vec<Part>,
        rules: DayRules,
        names: Names,
    ) -> Result<Option<AttendanceItemExample>, AppError> {
        let mut month = self.month(code, rules);
        let of_run = RunRules::of(BTreeMap::from([(code.to_owned(), whole)]))?;
        if !of_run.in_words(names).apply(&mut month).is_empty() {
            return Ok(None);
        }
        let (amount, limited) = if code == PENALTY {
            // Without a base of its own a penalty is priced from the basic salary.
            let base = match month.bases.get(PENALTY) {
                Some(base) => base.monthly.to_halalas().ok_or_else(AppError::internal)?,
                None => month.basic,
            };
            let wage = base.min(month.monthly_wage());
            (self.penalty(wage), base > wage)
        } else {
            let result = calculate(&month);
            let lines = || result.lines.iter().filter(|line| line.code == code);
            let moved = |line: &crate::calc::PayLine| {
                let rule = line.formula.as_ref();
                rule.is_some_and(|rule| rule.lowered_to.is_some() || rule.raised_to.is_some())
            };
            (lines().map(|line| line.amount).sum(), lines().any(moved))
        };
        Ok(Some(AttendanceItemExample {
            quantity: self.quantity,
            unit: if in_hours(code) {
                ExampleUnit::Hours
            } else {
                ExampleUnit::Days
            },
            amount: Money::from_halalas(amount),
            limited,
        }))
    }

    fn penalty(&self, monthly: i64) -> i64 {
        let days = discipline::rules::Penalty {
            kind: discipline::rules::PenaltyKind::Suspension,
            deduction_bp: None,
            suspension_days: Some(self.quantity),
        };
        days.amount(monthly)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::item_base::{BASE_ITEMS, built_in, whole};

    fn sample(quantity: i32) -> AttendanceItemSample {
        let item = |code: &str, sar: i64| AttendanceItemSampleAmount {
            code: code.to_owned(),
            amount: Money::from_halalas(sar * 100),
        };
        AttendanceItemSample {
            basic_salary: Money::from_halalas(600_000),
            items: vec![
                item(HOUSING, 1_500),
                item("TRANSPORT", 600),
                item(OTHER, 900),
            ],
            quantity,
        }
    }

    fn base(parts: &str) -> Vec<Part> {
        serde_json::from_str(parts).unwrap()
    }

    fn of(code: &str, quantity: i32, base: &[Part]) -> AttendanceItemExample {
        let rules = DayRules::default();
        let whole = whole(code, base).unwrap();
        let example = sample(quantity).example(code, whole, rules, BTreeMap::new());
        example.unwrap().unwrap()
    }

    #[test]
    fn a_day_and_an_hour_as_a_payslip_takes_them() {
        // The full wage is 9,000: a day 300, an hour of 8 a day 37.50.
        for code in [ABSENCE, UNPAID_LEAVE, MISSING_PUNCH] {
            let example = of(code, 2, &built_in(code));
            assert_eq!(example.amount.halalas(), 60_000, "{code}");
            assert_eq!(example.unit, ExampleUnit::Days);
            assert!(!example.limited);
        }
        for code in [LATE, EARLY_LEAVE, SHORT_HOURS] {
            let example = of(code, 2, &built_in(code));
            assert_eq!(example.amount.halalas(), 7_500, "{code}");
            assert_eq!(example.unit, ExampleUnit::Hours);
        }
        // A quarter of a day is not paid.
        let sick = of(SICK_LEAVE_REDUCED, 2, &built_in(SICK_LEAVE_REDUCED));
        assert_eq!(sick.amount.halalas(), 15_000);
        // The basic salary only: 200 a day.
        let basic = base(r#"[{"type":"VARIABLE","key":"BASIC_SALARY"}]"#);
        assert_eq!(of(ABSENCE, 1, &basic).amount.halalas(), 20_000);
        assert_eq!(of(PENALTY, 1, &built_in(PENALTY)).amount.halalas(), 20_000);
        // 37.50 and half of 25 on top, twice.
        let overtime = of(OVERTIME, 2, &built_in(OVERTIME));
        assert_eq!(overtime.amount.halalas(), 10_000);
        assert!(!overtime.limited);
    }

    #[test]
    fn the_law_limits_it_and_the_example_says_so() {
        let twice = base(
            r#"[{"type":"VARIABLE","key":"FULL_PACKAGE"},{"type":"OPERATOR","name":"PLUS"},
                {"type":"VARIABLE","key":"FULL_PACKAGE"}]"#,
        );
        for code in [ABSENCE, LATE, PENALTY] {
            let (limited, plain) = (of(code, 1, &twice), {
                let full = base(r#"[{"type":"VARIABLE","key":"FULL_PACKAGE"}]"#);
                of(code, 1, &full)
            });
            assert!(limited.limited && !plain.limited, "{code}");
            assert_eq!(limited.amount, plain.amount, "{code}");
        }
        let basic = base(r#"[{"type":"VARIABLE","key":"BASIC_SALARY"}]"#);
        let overtime = of(OVERTIME, 1, &basic);
        assert!(overtime.limited);
        assert_eq!(overtime.amount.halalas(), 5_000);
    }

    #[test]
    fn every_item_has_an_example_and_bad_numbers_are_named() {
        for code in BASE_ITEMS {
            assert!(of(code, 1, &built_in(code)).amount.halalas() > 0, "{code}");
        }
        let in_use = [
            (HOUSING, true),
            (OTHER, true),
            ("TRANSPORT", true),
            ("GONE", false),
        ];
        let in_use = in_use.map(|(code, on)| (code.to_owned(), on)).into();
        assert!(sample(1).problems(ABSENCE, &in_use).is_empty());
        // The whole month is the most: 30 days of it, never more than he earns (q1088-2).
        for code in BASE_ITEMS {
            let most = if in_hours(code) { 31 } else { 30 };
            assert!(sample(most).problems(code, &in_use).is_empty(), "{code}");
            let more = sample(most + 1).problems(code, &in_use);
            let more: Vec<_> = more
                .iter()
                .map(|p| (p.field.as_str(), p.code.as_str()))
                .collect();
            assert_eq!(more, [("sample.quantity", "OUT_OF_RANGE")], "{code}");
        }
        let month = of(ABSENCE, 30, &built_in(ABSENCE));
        assert_eq!((month.amount.halalas(), month.limited), (900_000, false));
        let mut bad = sample(32);
        bad.basic_salary = Money::from_halalas(-1);
        bad.items.push(AttendanceItemSampleAmount {
            code: HOUSING.to_owned(),
            amount: Money::from_halalas(1),
        });
        bad.items.push(AttendanceItemSampleAmount {
            code: "GONE".to_owned(),
            amount: Money::from_halalas(-1),
        });
        let found: Vec<(String, String)> = bad
            .problems(OVERTIME, &in_use)
            .into_iter()
            .map(|one| (one.field, one.code))
            .collect();
        let wanted = [
            ("sample.basic_salary", "OUT_OF_RANGE"),
            ("sample.quantity", "OUT_OF_RANGE"),
            ("sample.items[3].code", "REPEATED"),
            ("sample.items[4].code", "INVALID_VALUE"),
            ("sample.items[4].amount", "OUT_OF_RANGE"),
        ];
        let wanted = wanted.map(|(field, code)| (field.to_owned(), code.to_owned()));
        assert_eq!(found, wanted);
    }
}
