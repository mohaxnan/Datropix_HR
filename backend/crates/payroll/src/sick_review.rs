//! Locked payslips that took too much for sick leave (T-0228). Until T-0228 the tiers of Art. 117 were
//! counted over the 365 days before each leave; the law counts them in a year that starts with the first
//! sick leave ([`leave::law::tier_days`]). Almost always that takes less. Only a leave over the end of a
//! sick year can push a later one into a lower tier than before: such a payslip paid more, is not listed, and
//! nothing is taken back.
//!
//! What is compared are the leaves the payslip counted: as at the confirmation of its attendance sheet, else
//! as at the lock or at its last correction. A leave that changed since is settled by its own difference or
//! correction, so no money is shown twice.
//!
//! This is a list for HR, nothing more: no payslip changes and nothing is paid by it. HR opens the
//! payslip and makes a correction ([`crate::corrections`]); its figures are the ones that count, and
//! the payslip then leaves the list.

use std::collections::BTreeMap;

use access::Caller;
use chrono::{DateTime, NaiveDate, Utc};
use kernel::{AppError, EmployeeRef, Money};
use leave::law::{FULL_PAY_BP, PayTier};
use leave::payroll::SickSpan;
use serde::Serialize;
use uuid::Uuid;

use crate::attendance_difference::sick_days_given_back;
use crate::attendance_month::{AttendanceRates, RaisedRates};
use crate::calc::{
    DayBasis, DayPrice, LineKind, LineUnit, PayLine, SICK_LEAVE_REDUCED, WORK_DAYS_DEDUCTED,
    counted, days_x100_of, mul_div,
};
use crate::corrections::{PayslipCorrectionWaitsFor, month_text, waits_for};
use crate::item_base::{ABSENCE, ItemBase, MISSING_PUNCH, UNPAID_LEAVE, days_at_their_base};
use crate::payslips::PayslipFacts;
use crate::work_days::Employment;
use crate::{Payroll, RUN_READ, query_failed};

/// A locked payslip that would have been higher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UnderpaidSickLeave {
    /// Correct it at `/v1/payroll/runs/{run_id}/payslips/{employee.id}/corrections`.
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub employee: EmployeeRef,
    /// What the payslip took for sick days, or its last correction that stands.
    pub paid_deduction: Money,
    /// What it should have taken.
    pub right_deduction: Money,
    /// `paid_deduction` − `right_deduction`, always > 0. The correction can differ when something else of the
    /// month changed too.
    pub difference: Money,
    /// Who pays it once the correction is made.
    pub waits_for: PayslipCorrectionWaitsFor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UnderpaidSickLeaveList {
    /// The oldest month first, then by employee code.
    pub items: Vec<UnderpaidSickLeave>,
    /// The sum of `difference`.
    pub total_difference: Money,
}

/// (run, employee, month start and end, locked or corrected at, lines that stand, full wage of a correction,
/// facts, day basis of the run, what a later raise priced the month from)
type Row = (
    Uuid,
    Uuid,
    NaiveDate,
    NaiveDate,
    DateTime<Utc>,
    serde_json::Value,
    Option<i64>,
    serde_json::Value,
    String,
    Option<serde_json::Value>,
);

/// The sick days of a payslip below full pay: days × share not paid, and the amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Taken {
    weight: i64,
    amount: i64,
}

fn taken(lines: &[PayLine]) -> Taken {
    let mut taken = Taken {
        weight: 0,
        amount: 0,
    };
    for line in lines.iter().filter(|line| line.code == SICK_LEAVE_REDUCED) {
        // A line without days was typed by hand: HR has decided about it.
        if let (Some(days), Some(share)) = (line.quantity, line.rate_bp) {
            taken.weight += days * i64::from(share);
            taken.amount += line.amount;
        }
    }
    taken
}

/// What the right tiers would have taken; `None` when it is not less than what was taken. The wage is the
/// one of the payslip; a payslip from before it was stored is scaled from its own amount. None as well when the base of his sick
/// days could not be worked out.
fn right_amount(
    paid: Taken,
    right: &[PayTier],
    wage: Option<i64>,
    base: Option<&ItemBase>,
    price: DayPrice,
) -> Option<i64> {
    if base.is_some_and(|base| base.problem.is_some()) {
        return None;
    }
    let weight_of = |tier: &PayTier| i64::from(tier.days) * i64::from(FULL_PAY_BP - tier.pay_bp);
    let weight: i64 = right.iter().map(weight_of).sum();
    if weight >= paid.weight {
        return None;
    }
    let amount = match wage.filter(|wage| *wage > 0) {
        Some(wage) => right
            .iter()
            .map(|tier| {
                let amount = mul_div(
                    i128::from(wage),
                    i128::from(weight_of(tier)),
                    i128::from(price.taken_off()) * i128::from(FULL_PAY_BP),
                );
                let Some(base) = base else { return amount };
                let line = PayLine {
                    rate_bp: Some(FULL_PAY_BP - tier.pay_bp),
                    ..counted(
                        SICK_LEAVE_REDUCED,
                        LineKind::Deduction,
                        amount,
                        i64::from(tier.days),
                        LineUnit::Days,
                    )
                };
                days_at_their_base(line, base, price).amount
            })
            .sum(),
        None => mul_div(
            i128::from(paid.amount),
            i128::from(weight),
            i128::from(paid.weight),
        ),
    };
    (amount < paid.amount).then_some(amount)
}

/// [`right_amount`] in a month whose unpaid days have a limit together (q1085-5). One whose pay changed inside it lays its days without pay on the days of the lower pay
/// first, so the day that goes is the last one laid, at the wage of its own days, and not at the average of them all.
fn right_in_a_changed_month(
    paid: Taken,
    lines: &[PayLine],
    right: &[PayTier],
    rates: &AttendanceRates,
    price: DayPrice,
) -> Option<i64> {
    let unknown = rates.bases.get(SICK_LEAVE_REDUCED);
    if unknown.is_some_and(|base| base.problem.is_some()) {
        return None;
    }
    let weight_of = |tier: &PayTier| i64::from(tier.days) * i64::from(FULL_PAY_BP - tier.pay_bp);
    if right.iter().map(weight_of).sum::<i64>() >= paid.weight {
        return None;
    }
    let (mut was, mut is) = (BTreeMap::new(), BTreeMap::new());
    let mut beside_x100 = 0;
    for line in lines {
        match (line.code.as_str(), line.quantity, line.rate_bp) {
            (SICK_LEAVE_REDUCED, Some(days), Some(share)) => {
                *was.entry(share).or_default() += days;
            }
            (ABSENCE | MISSING_PUNCH | UNPAID_LEAVE | WORK_DAYS_DEDUCTED, _, _) => {
                beside_x100 += days_x100_of(line).unwrap_or(0);
            }
            _ => {}
        }
    }
    for tier in right.iter().filter(|tier| tier.pay_bp < FULL_PAY_BP) {
        *is.entry(FULL_PAY_BP - tier.pay_bp).or_default() += i64::from(tier.days);
    }
    let back = sick_days_given_back(rates, price, beside_x100, was, is);
    (back > 0).then(|| (paid.amount - back).max(0))
}

/// The days a payslip of the month `from..=to` counted (T-0288): a leave never begins before he was hired.
pub(crate) fn days_counted(
    facts: &PayslipFacts,
    (from, to): (NaiveDate, NaiveDate),
) -> (NaiveDate, NaiveDate) {
    let employment = facts.employment.as_ref();
    let first = employment.map_or(from, |e| e.first_day.as_naive());
    let last = employment.map_or(to, |e| e.last_day.as_naive());
    let window = facts.attendance.as_ref();
    let window = window.and_then(|used| used.window.as_ref());
    match window.map(|window| (window.from.as_naive(), window.to.as_naive())) {
        Some((begins, ends)) if first == from => (begins, last.min(ends)),
        Some((_, ends)) => (first, last.min(ends)),
        None => (first, last),
    }
}

/// Needs `payroll.run.read`. Every locked payslip of the company that took more for sick leave than the sick
/// year of Art. 117 allows and is not corrected yet. Reads only.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
) -> Result<UnderpaidSickLeaveList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.run_id, p.employee_id, r.period_start, r.period_end, COALESCE(c.created_at, r.locked_at), \
         COALESCE(c.right_lines, p.lines), c.monthly_wage, p.facts, r.day_basis, raised.attendance_rates \
         FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         LEFT JOIN LATERAL (SELECT k.right_lines, k.monthly_wage, k.created_at FROM payroll_payslip_corrections k \
             WHERE k.tenant_id = p.tenant_id AND k.run_id = p.run_id AND k.employee_id = p.employee_id \
               AND k.cancel_reason IS DISTINCT FROM 'MISTAKE' ORDER BY k.seq DESC LIMIT 1) c ON true \
         LEFT JOIN LATERAL (SELECT k.attendance_rates FROM payroll_payslip_corrections k \
             WHERE k.tenant_id = p.tenant_id AND k.run_id = p.run_id AND k.employee_id = p.employee_id \
               AND k.attendance_rates IS NOT NULL AND k.cancel_reason IS DISTINCT FROM 'MISTAKE' \
             ORDER BY k.seq DESC LIMIT 1) raised ON true \
         WHERE p.tenant_id = $1 AND r.status = 'LOCKED' AND p.lines @> $2 \
         ORDER BY r.period_start, p.employee_code, p.run_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(serde_json::json!([{ "code": SICK_LEAVE_REDUCED }]))
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read locked payslips with sick days"))?;

    let mut read = Vec::with_capacity(rows.len());
    for row in rows {
        let facts: PayslipFacts =
            serde_json::from_value(row.7.clone()).map_err(|_| AppError::internal())?;
        read.push((row, facts));
    }
    let versions_of = |facts: &PayslipFacts| -> Vec<Uuid> {
        let sheets = facts.attendance.iter().flat_map(|used| &used.sheets);
        sheets.filter_map(|sheet| sheet.version_id).collect()
    };
    let versions: Vec<Uuid> = read
        .iter()
        .flat_map(|(_, facts)| versions_of(facts))
        .collect();
    let confirmed = attendance::sheet::versions_confirmed_at(&mut tx, &versions).await?;
    // Paid without the sheet: the leave his run counted is the one of its lock (q1106-12).
    let without = attendance::sheet::paid_without_of(&mut tx, &versions).await?;

    let mut paid = Vec::with_capacity(read.len());
    let mut spans = Vec::with_capacity(read.len());
    for ((run_id, employee_id, from, to, closed_at, lines, wage, _, day_basis, raised), facts) in
        read
    {
        let confirmed_at = versions_of(&facts)
            .iter()
            .filter(|version| !without.contains_key(&(**version, employee_id)))
            .filter_map(|version| confirmed.get(version).copied())
            .max();
        let lines: Vec<PayLine> =
            serde_json::from_value(lines).map_err(|_| AppError::internal())?;
        let days = days_counted(&facts, (from, to));
        // The base of that run (T-0280 S3d).
        let rates = facts.attendance.and_then(|used| used.rates);
        let raised: Option<RaisedRates> = raised
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| AppError::internal())?;
        let changed = rates
            .clone()
            .map(|rates| match &raised {
                Some(raised) => rates.at(raised),
                None => rates,
            })
            .filter(|rates| !rates.stretches.is_empty() || rates.fixed_pay.is_some());
        let base = rates.and_then(|mut rates| rates.bases.remove(SICK_LEAVE_REDUCED));
        let employment = facts.employment;
        spans.push(SickSpan {
            employee_id,
            first: days.0,
            last: days.1,
            closed_at: Some(confirmed_at.unwrap_or(closed_at)),
        });
        let wage = wage.or(employment.as_ref().map(Employment::wage_of_days));
        let price = DayPrice {
            day_basis: DayBasis::from_db(&day_basis).ok_or_else(AppError::internal)?,
            days_in_month: (to - from).num_days() + 1,
        };
        paid.push((run_id, employee_id, from, lines, wage, base, price, changed));
    }
    let tiers = leave::payroll::sick_reduced_in(&mut tx, &spans).await?;
    let found: Vec<(Uuid, Uuid, NaiveDate, i64, i64)> = paid
        .into_iter()
        .zip(&tiers)
        .filter_map(
            |((run_id, employee_id, from, lines, wage, base, price, changed), right)| {
                let paid = taken(&lines);
                let right = match &changed {
                    Some(rates) => right_in_a_changed_month(paid, &lines, right, rates, price)?,
                    None => right_amount(paid, right, wage, base.as_ref(), price)?,
                };
                Some((run_id, employee_id, from, paid.amount, right))
            },
        )
        .collect();

    let mut people: Vec<Uuid> = found.iter().map(|row| row.1).collect();
    people.sort_unstable();
    people.dedup();
    let waits = waits_for(&mut tx, &people).await?;
    let org = module.attendance.approvals.org.clone();
    let names = org.names(&mut tx, &people).await?;
    tx.commit().await?;

    let mut total = 0;
    let mut items = Vec::with_capacity(found.len());
    for (run_id, employee_id, from, paid, right) in found {
        total += paid - right;
        items.push(UnderpaidSickLeave {
            run_id,
            month: month_text(from),
            employee: names
                .get(&employee_id)
                .cloned()
                .ok_or_else(AppError::internal)?,
            paid_deduction: Money::from_halalas(paid),
            right_deduction: Money::from_halalas(right),
            difference: Money::from_halalas(paid - right),
            waits_for: waits
                .get(&employee_id)
                .copied()
                .unwrap_or(PayslipCorrectionWaitsFor::NextRun),
        });
    }
    Ok(UnderpaidSickLeaveList {
        items,
        total_difference: Money::from_halalas(total),
    })
}

/// What the right tiers take, for [`crate::saved_amounts`].
#[cfg(test)]
pub(crate) fn saved_examples() -> Vec<String> {
    let paid = Taken {
        weight: 20 * i64::from(FULL_PAY_BP),
        amount: 900_000,
    };
    let base = crate::saved_amounts::base_of(7_000);
    let mut rows = Vec::new();
    for (days, pay_bp) in [(3, 7_500), (11, 7_500), (7, 0)] {
        let tiers = [PayTier { days, pay_bp }];
        for (name, base) in [("full wage", None), ("base", Some(&base))] {
            let right = right_amount(paid, &tiers, Some(1_001_489), base, DayPrice::default());
            rows.push(format!("sick {name} {days} at {pay_bp} = {right:?}"));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tier(days: i32, pay_bp: i32) -> PayTier {
        PayTier { days, pay_bp }
    }

    /// q1085-5: 15 days at 6 000, then 15 at 9 000. Sixteen sick days without pay took 15 x 200.00 + 300.00; the one that goes is given
    /// back at 300.00, and not at their average of 206.25. With an absence beside them it is the same day, and the days that lose a
    /// part are priced from the lower pay.
    #[test]
    fn a_sick_day_of_a_month_with_a_raise_goes_at_the_pay_of_its_own_days() {
        use crate::calc::WageStretch;
        let stretch = |days: i64, wage: i64| WageStretch {
            days,
            monthly_wage: wage,
            days_wage: wage,
            monthly_basic: wage,
        };
        let rates: AttendanceRates = serde_json::from_value(serde_json::json!({
            "monthly_wage": 900_000, "days_wage": 618_750, "monthly_basic": 900_000, "weekly_hours": 48,
            "work_days_per_week": 6, "overtime_day": "EIGHT_OR_CONTRACT",
            "stretches": [stretch(15, 600_000), stretch(15, 900_000)],
        }))
        .unwrap();
        let of_days = |code: &str, days: i64, amount: i64, rate_bp: Option<i32>| PayLine {
            rate_bp,
            ..counted(code, LineKind::Deduction, amount, days, LineUnit::Days)
        };
        let right = |lines: &[PayLine], tiers: &[PayTier]| {
            right_in_a_changed_month(taken(lines), lines, tiers, &rates, DayPrice::default())
        };
        let sixteen = [of_days(SICK_LEAVE_REDUCED, 16, 330_000, Some(FULL_PAY_BP))];
        assert_eq!(right(&sixteen, &[tier(15, 0)]), Some(300_000));
        assert_eq!(right(&sixteen, &[tier(14, 0)]), Some(280_000));
        assert_eq!(right(&sixteen, &[]), Some(0));
        assert_eq!(right(&sixteen, &[tier(16, 0)]), None);
        // Fifteen sick and one absent, all at the average: 16 x 206.25.
        let beside = [
            of_days(ABSENCE, 1, 20_625, None),
            of_days(SICK_LEAVE_REDUCED, 15, 309_375, Some(FULL_PAY_BP)),
        ];
        assert_eq!(right(&beside, &[tier(14, 0)]), Some(279_375));
        // q1100-1: a day and a half beside fourteen sick days take 15 x 200.00 + 150.00; with thirteen it is half a day less at
        // 300.00 and half a day less at 200.00.
        let half = PayLine {
            quantity_x100: Some(150),
            ..of_days(ABSENCE, 1, 30_484, None)
        };
        let beside = [
            half,
            of_days(SICK_LEAVE_REDUCED, 14, 284_516, Some(FULL_PAY_BP)),
        ];
        assert_eq!(right(&beside, &[tier(13, 0)]), Some(259_516));
        let quarter = [of_days(
            SICK_LEAVE_REDUCED,
            10,
            50_000,
            Some(FULL_PAY_BP - 7_500),
        )];
        assert_eq!(right(&quarter, &[tier(4, 7_500)]), Some(20_000));
    }

    /// TC-SL-05 on a wage of 6,000.00: ten days at 75 % took 500.00.
    #[test]
    fn only_a_smaller_deduction_is_listed() {
        let paid = Taken {
            weight: 10 * 2_500,
            amount: 50_000,
        };
        let wage = Some(600_000);
        assert_eq!(
            right_amount(paid, &[], wage, None, DayPrice::default()),
            Some(0)
        );
        assert_eq!(
            right_amount(paid, &[tier(4, 7_500)], wage, None, DayPrice::default()),
            Some(20_000)
        );
        // Without the wage: the same, from the payslip's own amount.
        assert_eq!(
            right_amount(paid, &[tier(4, 7_500)], None, None, DayPrice::default()),
            Some(20_000)
        );
        // The same or more is no case for HR: nothing is taken back.
        assert_eq!(
            right_amount(paid, &[tier(10, 7_500)], wage, None, DayPrice::default()),
            None
        );
        assert_eq!(
            right_amount(paid, &[tier(10, 0)], wage, None, DayPrice::default()),
            None
        );
        // Typed by hand: no days on the line.
        let typed = Taken {
            weight: 0,
            amount: 0,
        };
        assert_eq!(
            right_amount(typed, &[], wage, None, DayPrice::default()),
            None
        );
        // By the days of the calendar (T-0286): four days at a quarter are a day, 6 000 / 31, and never more than 6 000 / 30.
        for (days_in_month, amount) in [(31, 19_355), (28, 20_000)] {
            let price = DayPrice {
                day_basis: DayBasis::CalendarDays,
                days_in_month,
            };
            let right = right_amount(paid, &[tier(4, 7_500)], wage, None, price);
            assert_eq!(right, Some(amount));
        }
    }
}
