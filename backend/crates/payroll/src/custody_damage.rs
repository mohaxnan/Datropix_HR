//! Charges for damaged or lost custody items on a payslip (card T-0154 B3): the limits the calculation
//! passes to [`custody::payroll`] and what of its answer stands on the payslip. Labour Law Art. 91: at
//! most five days' wage a month, beside the caps of the penalties; Art. 93: inside what loans and
//! penalties left of half the wage.

use std::collections::HashMap;

use custody::payroll::{DamageLimits, Held, LINE_CODE};
use discipline::payroll::PenaltyLimits;
use uuid::Uuid;

use crate::payslips::{CarriedLine, CarryReason};

pub(crate) fn is_line_code(code: &str) -> bool {
    code == LINE_CODE
}

/// The room of each employee after his penalties were held. The monthly cap is the one of a penalty
/// kind (five days of the same daily wage), used here for the charges alone.
pub(crate) fn limits(
    penalties: &HashMap<Uuid, PenaltyLimits>,
    held: &HashMap<Uuid, discipline::payroll::Held>,
) -> HashMap<Uuid, DamageLimits> {
    penalties
        .iter()
        .map(|(employee, limits)| {
            let taken: i64 = held
                .get(employee)
                .map_or(0, |h| h.lines.iter().map(|(_, amount)| amount).sum());
            let limits = DamageLimits {
                monthly_cap: limits.deduction_cap,
                budget: (limits.budget - taken).max(0),
            };
            (*employee, limits)
        })
        .collect()
}

/// The deduction line of this month, if any.
pub(crate) fn line(held: &Held) -> Option<(String, i64)> {
    (held.taken > 0).then(|| (LINE_CODE.to_owned(), held.taken))
}

/// What waits for a later month, and why. Without a contract there is no pay to take it from.
pub(crate) fn carried(held: &Held, has_contract: bool) -> Vec<CarriedLine> {
    let cap = if has_contract {
        CarryReason::Art91MonthlyDamageCap
    } else {
        CarryReason::NoContract
    };
    [
        (held.over_cap, cap),
        (held.over_budget, CarryReason::Art93HalfWageCap),
        (held.objected, CarryReason::ObjectionPending),
    ]
    .into_iter()
    .filter(|(amount, _)| *amount > 0)
    .map(|(amount, reason)| CarriedLine {
        code: LINE_CODE.to_owned(),
        amount,
        reason,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn penalties_come_before_charges_in_the_half_wage_budget() {
        let employee = Uuid::from_u128(1);
        let penalties = HashMap::from([(
            employee,
            PenaltyLimits {
                deduction_cap: 500,
                suspension_cap: 500,
                budget: 800,
            },
        )]);
        let held = HashMap::from([(
            employee,
            discipline::payroll::Held {
                lines: vec![("DISCIPLINARY_DEDUCTION".to_owned(), 300)],
                ..Default::default()
            },
        )]);
        let room = limits(&penalties, &held)[&employee];
        assert_eq!((room.monthly_cap, room.budget), (500, 500));
        assert_eq!(limits(&penalties, &HashMap::new())[&employee].budget, 800);
    }

    #[test]
    fn what_waits_says_why() {
        let held = Held {
            taken: 5,
            over_cap: 10,
            over_budget: 0,
            objected: 20,
        };
        assert_eq!(line(&held), Some(("CUSTODY_DAMAGE".to_owned(), 5)));
        assert_eq!(line(&Held::default()), None);
        let reasons = |has_contract| -> Vec<(i64, CarryReason)> {
            carried(&held, has_contract)
                .into_iter()
                .map(|c| (c.amount, c.reason))
                .collect()
        };
        assert_eq!(
            reasons(true),
            [
                (10, CarryReason::Art91MonthlyDamageCap),
                (20, CarryReason::ObjectionPending)
            ]
        );
        assert_eq!(reasons(false)[0].1, CarryReason::NoContract);
    }
}
