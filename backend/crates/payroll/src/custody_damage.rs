//! Charges for damaged or lost custody items on a payslip (card T-0154 B3): the limits the calculation
//! passes to [`custody::payroll`] and what of its answer stands on the payslip. Labour Law Art. 91: at
//! most five days' wage a month, beside the caps of the penalties; Art. 93: inside what loans and
//! penalties left of half the wage.

use std::collections::HashMap;

use chrono::NaiveDate;
use custody::payroll::{DamageLimits, Held, LINE_CODE};
use discipline::payroll::PenaltyLimits;
use kernel::CivilDate;
use uuid::Uuid;

use crate::payslips::{CarriedLine, CarryReason, Payslip};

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

/// Not pay of this run and not held by it: a charge he may still object to, or did. That such a note
/// changes does not make the run out of date; when the charge is taken, its line does.
pub(crate) fn only_waits(line: &CarriedLine) -> bool {
    is_line_code(&line.code)
        && matches!(
            line.reason,
            CarryReason::ObjectionWindow | CarryReason::ObjectionPending
        )
}

/// The day on which a run is compared with its inputs: `today`, but not later than the first day until which a
/// charge waits on its payslips, nor than the day it was calculated when a charge waits there because he was
/// not told. So a window that ends between the calculation and the lock does not refuse
/// the run: the charge is left to the next calculation.
pub(crate) fn compared_on(
    stored: &[Payslip],
    calculated_on: Option<NaiveDate>,
    today: NaiveDate,
) -> NaiveDate {
    stored
        .iter()
        .flat_map(|p| &p.facts.carried_forward)
        .filter(|line| line.reason == CarryReason::ObjectionWindow)
        .filter_map(|line| line.until.map(|until| until.as_naive()).or(calculated_on))
        .fold(today, NaiveDate::min)
}

/// What waits for a later month, and why. Without a contract there is no pay to take it from.
pub(crate) fn carried(held: &Held, has_contract: bool) -> Vec<CarriedLine> {
    let cap = if has_contract {
        CarryReason::Art91MonthlyDamageCap
    } else {
        CarryReason::NoContract
    };
    let waiting = held
        .waiting
        .iter()
        .map(|&(amount, until)| (amount, CarryReason::ObjectionWindow, until));
    [
        (held.over_cap, cap, None),
        (held.over_budget, CarryReason::Art93HalfWageCap, None),
        (held.objected, CarryReason::ObjectionPending, None),
    ]
    .into_iter()
    .chain(waiting)
    .filter(|(amount, ..)| *amount > 0)
    .map(|(amount, reason, until)| CarriedLine {
        code: LINE_CODE.to_owned(),
        amount,
        reason,
        until: until.map(CivilDate::from_naive),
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
            waiting: vec![(30, NaiveDate::from_ymd_opt(2026, 12, 31)), (40, None)],
            charges: Vec::new(),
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
                (20, CarryReason::ObjectionPending),
                (30, CarryReason::ObjectionWindow),
                (40, CarryReason::ObjectionWindow)
            ]
        );
        assert_eq!(reasons(false)[0].1, CarryReason::NoContract);
        let until = carried(&held, true)[2].until.unwrap();
        assert_eq!(until.to_string(), "2026-12-31");
    }
}
