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

#[cfg(test)]
mod tests {
    use super::*;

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
