//! The installment schedule (pure): `count` monthly installments from `first_month`, equal
//! amounts in halalas, the LAST installment takes the rounding remainder so the sum is exactly the
//! principal.

use chrono::{Datelike, Months, NaiveDate};

/// One planned installment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Planned {
    pub seq: i32,
    /// First day of the month.
    pub due_month: NaiveDate,
    pub amount: i64,
}

/// The first day of `date`'s month.
pub fn month_start(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap_or(date)
}

/// The schedule; empty when `count < 1` or `principal < count` (every installment ≥ 1 halala).
pub fn plan(principal: i64, count: i32, first_month: NaiveDate) -> Vec<Planned> {
    if count < 1 || principal < i64::from(count) {
        return Vec::new();
    }
    let n = i64::from(count);
    let base = principal / n;
    let first = month_start(first_month);
    (1..=count)
        .filter_map(|seq| {
            let due_month = first.checked_add_months(Months::new(u32::try_from(seq - 1).ok()?))?;
            let amount = if seq == count {
                principal - base * (n - 1)
            } else {
                base
            };
            Some(Planned {
                seq,
                due_month,
                amount,
            })
        })
        .collect()
}

/// The schedule for a monthly amount (T-0154): `ceil(principal / monthly)` installments of
/// `monthly`, the LAST one takes what is left (≤ `monthly`). Empty when `monthly < 1` or
/// `principal < 1`.
pub fn plan_by_amount(principal: i64, monthly: i64, first_month: NaiveDate) -> Vec<Planned> {
    if monthly < 1 || principal < 1 {
        return Vec::new();
    }
    let count = (principal + monthly - 1) / monthly;
    let Ok(count) = i32::try_from(count) else {
        return Vec::new();
    };
    let first = month_start(first_month);
    (1..=count)
        .filter_map(|seq| {
            let due_month = first.checked_add_months(Months::new(u32::try_from(seq - 1).ok()?))?;
            let amount = if seq == count {
                principal - monthly * i64::from(count - 1)
            } else {
                monthly
            };
            Some(Planned {
                seq,
                due_month,
                amount,
            })
        })
        .collect()
}

/// `month` + `n` months (first day kept); `month` itself when out of range.
pub fn add_months(month: NaiveDate, n: u32) -> NaiveDate {
    month_start(month)
        .checked_add_months(Months::new(n))
        .unwrap_or(month)
}

/// Whole months from `from`'s month to `to`'s month (negative when `to` is earlier).
pub fn months_between(from: NaiveDate, to: NaiveDate) -> i64 {
    (i64::from(to.year()) - i64::from(from.year())) * 12 + i64::from(to.month())
        - i64::from(from.month())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_by_monthly_amount_end_with_the_rest() {
        let plan = plan_by_amount(350_000, 70_000, d(2027, 1, 9));
        assert_eq!(plan.len(), 5);
        assert!(plan.iter().all(|p| p.amount == 70_000));
        let plan = plan_by_amount(100_000, 30_000, d(2027, 1, 1));
        assert_eq!(
            plan.iter().map(|p| p.amount).collect::<Vec<_>>(),
            vec![30_000, 30_000, 30_000, 10_000]
        );
        assert_eq!(plan[3].due_month, d(2027, 4, 1));
        assert!(plan_by_amount(100, 0, d(2027, 1, 1)).is_empty());
    }

    #[test]
    fn month_arithmetic() {
        assert_eq!(add_months(d(2026, 11, 15), 3), d(2027, 2, 1));
        assert_eq!(months_between(d(2026, 11, 1), d(2027, 2, 1)), 3);
        assert_eq!(months_between(d(2027, 2, 1), d(2026, 11, 30)), -3);
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn equal_installments_with_the_remainder_last() {
        let plan = plan(1_000_000, 3, d(2026, 11, 15));
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].due_month, d(2026, 11, 1));
        assert_eq!(plan[1].due_month, d(2026, 12, 1));
        assert_eq!(plan[2].due_month, d(2027, 1, 1));
        assert_eq!(
            plan.iter().map(|p| p.amount).collect::<Vec<_>>(),
            vec![333_333, 333_333, 333_334]
        );
        assert_eq!(plan.iter().map(|p| p.amount).sum::<i64>(), 1_000_000);
    }

    #[test]
    fn one_installment_advance() {
        let plan = plan(250_000, 1, d(2026, 12, 1));
        assert_eq!(
            plan,
            vec![Planned {
                seq: 1,
                due_month: d(2026, 12, 1),
                amount: 250_000
            }]
        );
    }

    #[test]
    fn impossible_plans_are_empty() {
        assert!(plan(100, 0, d(2026, 1, 1)).is_empty());
        assert!(plan(2, 3, d(2026, 1, 1)).is_empty());
    }
}
