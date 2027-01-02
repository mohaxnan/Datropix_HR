//! What a salary change dated in a closed month owes (T-0280 S7): `POST …/salary-changes/preview`. Nothing is stored.
//!
//! - **Which months.** Every month from the date on that a LOCKED run of his legal entity paid him in. Each is worked out
//!   twice from what its payslip counted, at the pay before and at the new pay; the difference is what he is owed.
//! - **What the payslip counted stays:** its days and minutes ([`as_paid`]), the day rules and the formulas of the run, the
//!   overtime hour as it was priced. Amounts that somebody typed, loans, penalties and the differences of other months do
//!   not move. Social insurance is not in the sum: only the wage it is counted on is named, before and now.
//! - **The months that are not worked out** are named with the reason ([`NotCalculatedReason`]).
//! - **Refused:** a month that is sent or approved, more than [`MAX_MONTHS`] closed months, a month that would come out
//!   lower, a formula that cannot be worked out, somebody whose last month is closed.
//!
//! The change is written and the transaction rolled back, so the preview reads exactly what the change would leave. The
//! runs are not held: whoever saves afterwards works it out again. Rights: as [`crate::salary::change`].

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use chrono::{Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use serde::Serialize;
use uuid::Uuid;

use crate::attendance_month::Basis;
use crate::calc::{
    Calculated, DAY_X100, EARLY_LEAVE, EmployeeMonth, LateRule, LineKind, PayLine, SHORT_HOURS,
    SICK_LEAVE_REDUCED, SickReduction, WORK_DAYS_ADDED, WORK_DAYS_DEDUCTED, calculate,
    days_x100_of,
};
use crate::components::known_allowances;
use crate::corrections::{names_on, payslip_of, standing_lines};
use crate::item_base::{ABSENCE, LATE, MISSING_PUNCH, OVERTIME, UNPAID_LEAVE};
use crate::item_rules::FORMULA_STOPPED;
use crate::payslips::Payslip;
use crate::runs::{PayrollRun, RunStatus, entries_of, load, months_of};
use crate::salary::{
    EmployeeSalaryChangeInput, State, begin, check_fields, hold_allowances, last_closed,
    legal_entity, month_closed, month_of, month_text, write,
};
use crate::time_locks::{PersonRun, runs_paying};
use crate::{Payroll, conflict, field_error};

/// A raise reaches back over at most so many closed months.
pub const MAX_MONTHS: usize = 12;

/// 409 detail code (field `effective_from`): more than [`MAX_MONTHS`] closed months.
pub const TOO_MANY_CLOSED_MONTHS: &str = "TOO_MANY_CLOSED_MONTHS";
/// 409 detail code (field `salary`), with `closed_month:<YYYY-MM>` for each month that would be paid less.
pub const LOWERED_IN_CLOSED_MONTH: &str = "LOWERED_IN_CLOSED_MONTH";
/// 409 detail code (field `effective_from`): his last month is closed, so no run can pay him the difference.
pub const LAST_MONTH_CLOSED: &str = "LAST_MONTH_CLOSED";

/// What the deductions of social insurance are called on a payslip.
const GOSI_EMPLOYEE: &str = "GOSI_EMPLOYEE";

/// Why a month from the date on is not worked out. What he is owed for it is paid outside the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NotCalculatedReason {
    /// The month was skipped.
    Skipped,
    /// No run ever paid him in it: for example from before the first run.
    NoRun,
    /// A locked run without a payslip or without a contract for him.
    NotPaid,
    /// A run of another legal entity paid him.
    OtherLegalEntity,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NotCalculatedMonth {
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub reason: NotCalculatedReason,
}

/// One item of a closed month that the new pay moves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryDifferenceItem {
    /// The earning or the deduction. What belongs to an earning (the days before joining) is counted in it.
    pub code: String,
    pub kind: LineKind,
    /// As the payslip of the month prints it.
    pub name_ar: String,
    pub name_en: String,
    /// At the pay before the change.
    pub before: Money,
    /// At the new pay.
    pub now: Money,
    /// What it means for the employee: above zero in his favour.
    pub difference: Money,
}

/// What one closed month owes him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryDifferenceMonth {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    /// Only the items that move.
    pub items: Vec<SalaryDifferenceItem>,
    /// All of them together, 0 or more.
    pub difference: Money,
    /// The wage social insurance is counted on in that month, before and now; null without social insurance. No share is
    /// taken with the difference: the company reports the new wage by hand.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub insurable_wage_before: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub insurable_wage_now: Option<Money>,
}

/// What a salary change would owe for closed months.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeSalaryChangePreview {
    pub effective_from: CivilDate,
    /// By month; empty when the date is after his last closed month.
    pub months: Vec<SalaryDifferenceMonth>,
    /// The months from the date on, up to his last closed one, that are not worked out.
    pub not_calculated: Vec<NotCalculatedMonth>,
    /// The differences of `months` together.
    pub total: Money,
}

/// A month of a locked run as it was paid.
struct ClosedMonth {
    run: PayrollRun,
    payslip: Payslip,
    /// After its corrections.
    lines: Vec<PayLine>,
    /// Codes that somebody typed in a correction.
    by_hand: BTreeSet<String>,
}

/// What `input` would owe for closed months. Refusals: those of [`crate::salary::change`] except `reason`, which is not read,
/// and a locked or skipped month; and the ones of the module text, all 409.
pub async fn preview(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
    input: &EmployeeSalaryChangeInput,
) -> Result<EmployeeSalaryChangePreview, AppError> {
    let mut tx = begin(module, caller).await?;
    let entity = legal_entity(&mut tx, employee_id).await?;
    let pay = check_fields(input, false)?;
    let from = input.effective_from.as_naive();
    let first = month_of(from)?;
    let mut known = known_allowances(&mut tx).await?;
    people::pay_changes::hold(&mut tx, caller, employee_id).await?;
    hold_allowances(&mut tx, employee_id).await?;
    let runs = runs_paying(&mut tx, employee_id, first, false).await?;
    let state = State::read(&mut tx, employee_id, from).await?;
    refuse_sent(&runs)?;
    refuse_left(&mut tx, employee_id, &runs).await?;

    let (closed, not_calculated) =
        closed_months(&mut tx, employee_id, entity, first, &runs).await?;
    let mut before = Vec::with_capacity(closed.len());
    for month in &closed {
        before.push(worked_out(module, &mut tx, month).await?);
    }
    // The reason is asked for when it is saved.
    write(&mut tx, caller, &state, input, pay, "preview", &mut known).await?;
    let mut months = Vec::with_capacity(closed.len());
    for (month, before) in closed.iter().zip(&before) {
        let now = worked_out(module, &mut tx, month).await?;
        months.push(difference_of(&mut tx, month, before, &now).await?);
    }
    tx.rollback().await?;

    refuse_lowered(&months)?;
    let total = months
        .iter()
        .try_fold(0i64, |sum, month| {
            sum.checked_add(month.difference.halalas())
        })
        .ok_or_else(AppError::internal)?;
    Ok(EmployeeSalaryChangePreview {
        effective_from: input.effective_from,
        months,
        not_calculated,
        total: Money::from_halalas(total),
    })
}

/// A month that is with the approvers, or approved, is paid soon by what it was calculated with.
fn refuse_sent(runs: &[PersonRun]) -> Result<(), AppError> {
    let sent = runs.iter().find(|(_, _, status)| {
        !matches!(
            RunStatus::from_db(status),
            Some(RunStatus::Draft | RunStatus::Calculated | RunStatus::Locked | RunStatus::Skipped)
        )
    });
    sent.map_or(Ok(()), |run| Err(month_closed(run)))
}

/// Only a later run can pay the difference: nobody has one after his last month.
async fn refuse_left(
    tx: &mut TenantTx,
    employee_id: Uuid,
    runs: &[PersonRun],
) -> Result<(), AppError> {
    let facts = people::directory::employee_facts(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let (Some(last_day), Some((_, closed, _))) = (facts.end_date, last_closed(runs)) else {
        return Ok(());
    };
    if month_of(last_day)? > *closed {
        return Ok(());
    }
    Err(conflict(
        "The last month of this person is closed: what he is owed belongs to his final settlement.",
        "effective_from",
        LAST_MONTH_CLOSED,
    ))
}

fn refuse_lowered(months: &[SalaryDifferenceMonth]) -> Result<(), AppError> {
    let lowered: Vec<&SalaryDifferenceMonth> = months
        .iter()
        .filter(|month| month.difference.halalas() < 0)
        .collect();
    if lowered.is_empty() {
        return Ok(());
    }
    let mut error = conflict(
        "This pays less for a month that is closed. Date a lower salary in an open month.",
        "salary",
        LOWERED_IN_CLOSED_MONTH,
    );
    error.details.extend(
        lowered
            .iter()
            .map(|month| field_error(format!("closed_month:{}", month.month), "LOWERED")),
    );
    Err(error)
}

/// The closed months from `first` on: what can be worked out, and the rest with the reason.
async fn closed_months(
    tx: &mut TenantTx,
    employee_id: Uuid,
    entity: Uuid,
    first: NaiveDate,
    runs: &[PersonRun],
) -> Result<(Vec<ClosedMonth>, Vec<NotCalculatedMonth>), AppError> {
    let locked = |status: &str| RunStatus::from_db(status) == Some(RunStatus::Locked);
    if runs.iter().filter(|(.., status)| locked(status)).count() > MAX_MONTHS {
        return Err(conflict(
            "This goes back over more than twelve closed months. Choose a later date.",
            "effective_from",
            TOO_MANY_CLOSED_MONTHS,
        ));
    }
    let Some((_, last, _)) = last_closed(runs) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut closed = Vec::new();
    // One reason for a month; a month that is worked out has none, also beside a run that did not pay him.
    let mut left_out: BTreeMap<NaiveDate, NotCalculatedReason> = BTreeMap::new();
    let mut month = first;
    while month <= *last {
        left_out.insert(month, NotCalculatedReason::NoRun);
        month = month
            .checked_add_months(Months::new(1))
            .ok_or_else(AppError::internal)?;
    }
    let mut runs: Vec<&PersonRun> = runs.iter().collect();
    runs.sort_by_key(|(id, month, _)| (*month, *id));
    let mut worked_out = BTreeSet::new();
    for (run_id, month, status) in runs {
        if !locked(status) {
            if RunStatus::from_db(status) == Some(RunStatus::Skipped) {
                left_out.insert(*month, NotCalculatedReason::Skipped);
            } else {
                // Still open: it pays the new wage itself.
                left_out.remove(month);
            }
            continue;
        }
        let run = load(tx, *run_id).await?.ok_or_else(AppError::not_found)?;
        let Some(payslip) = payslip_of(tx, *run_id, employee_id).await? else {
            left_out.insert(*month, NotCalculatedReason::NotPaid);
            continue;
        };
        if run.legal_entity_id != entity {
            left_out.insert(*month, NotCalculatedReason::OtherLegalEntity);
            continue;
        }
        if payslip.lines.is_empty() {
            left_out.insert(*month, NotCalculatedReason::NotPaid);
            continue;
        }
        let (lines, by_hand) = standing_lines(tx, &payslip).await?;
        worked_out.insert(*month);
        closed.push(ClosedMonth {
            run,
            payslip,
            lines,
            by_hand,
        });
    }
    left_out.retain(|month, _| !worked_out.contains(month));
    let left_out = left_out
        .into_iter()
        .map(|(month, reason)| NotCalculatedMonth {
            month: month_text(month),
            reason,
        })
        .collect();
    Ok((closed, left_out))
}

/// The month at the pay that is recorded now, with what its payslip counted.
async fn worked_out(
    module: &Payroll,
    tx: &mut TenantTx,
    closed: &ClosedMonth,
) -> Result<Calculated, AppError> {
    let run = &closed.run;
    let cannot = |code: &str, message: &str| {
        let mut error = conflict(message, "effective_from", code);
        error.details.push(field_error(
            format!("closed_month:{}", run.month),
            run.status.db_value(),
        ));
        error
    };
    let entries = entries_of(tx, run.id).await?;
    let to = Some(run.period_end.as_naive());
    let basis = Basis::of(run, std::slice::from_ref(&closed.payslip), to);
    let only = Some(closed.payslip.employee_id);
    // Boxed: it is the reading half of a calculation.
    let months = Box::pin(months_of(module, tx, run, &entries, basis, only)).await?;
    let person = months.people.into_iter().next();
    if person
        .as_ref()
        .is_some_and(|person| !person.facts.formula_stops.is_empty())
    {
        return Err(cannot(
            FORMULA_STOPPED,
            "A formula cannot be worked out for a closed month with the data of today. Repair the data, or date the raise after it.",
        ));
    }
    let month = person.and_then(|person| person.month).ok_or_else(|| {
        cannot(
            "NOT_IN_RUN",
            "A closed month that paid this person no longer covers him today. Repair his data, or date the raise after it.",
        )
    })?;
    Ok(calculate(&as_paid(
        month,
        &closed.lines,
        closed
            .payslip
            .facts
            .days_x100
            .map_or(0, |days| days.same_day_halves),
    )))
}

/// `month` with the days and minutes that `paid` counted, and without what does not follow the wage.
fn as_paid(mut month: EmployeeMonth, paid: &[PayLine], same_day_halves: i64) -> EmployeeMonth {
    let of = |code: &'static str| paid.iter().filter(move |line| line.code == code);
    let count = |code: &'static str| of(code).filter_map(|line| line.quantity).sum::<i64>();
    let days_x100 = |code: &'static str| of(code).filter_map(days_x100_of).sum::<i64>();
    month.set_days(days_x100(ABSENCE), days_x100(UNPAID_LEAVE), same_day_halves);
    month.not_worked_days = days_x100(MISSING_PUNCH) / DAY_X100;
    month.sick_reduced = of(SICK_LEAVE_REDUCED)
        .filter_map(|line| {
            Some(SickReduction {
                days: line.quantity?,
                deducted_bp: line.rate_bp?,
            })
        })
        .collect();
    // The line counts what was deducted: the minutes that are free are off already.
    month.late_minutes = count(LATE);
    month.late_rule = LateRule {
        by_minute: true,
        allowance_minutes: 0,
    };
    month.minutes.early_leave = count(EARLY_LEAVE);
    month.minutes.short = count(SHORT_HOURS);
    month.overtime_minutes = count(OVERTIME);
    if let Some(basis) = of(OVERTIME).find_map(|line| line.overtime.as_ref()) {
        month.overtime_day = basis.day_rule;
        month.overtime_premium_bp = basis.premium_bp;
    }
    month.days_added = count(WORK_DAYS_ADDED);
    month.days_deducted = count(WORK_DAYS_DEDUCTED);
    // The same on both sides.
    month.additions.clear();
    month.deductions.clear();
    month
}

async fn difference_of(
    tx: &mut TenantTx,
    closed: &ClosedMonth,
    before: &Calculated,
    now: &Calculated,
) -> Result<SalaryDifferenceMonth, AppError> {
    let moved = moved(closed, before, now);
    let all: Vec<PayLine> = before.lines.iter().chain(&now.lines).cloned().collect();
    let names = names_on(tx, &closed.payslip, &all).await?;
    let items: Vec<SalaryDifferenceItem> = moved
        .into_iter()
        .map(|((kind, code), (before, now))| {
            let (name_ar, name_en) = names
                .get(&code)
                .cloned()
                .unwrap_or_else(|| (code.clone(), code.clone()));
            SalaryDifferenceItem {
                code,
                kind,
                name_ar,
                name_en,
                before: Money::from_halalas(before),
                now: Money::from_halalas(now),
                difference: Money::from_halalas(in_his_favour(kind, before, now)),
            }
        })
        .collect();
    let difference = items.iter().map(|item| item.difference.halalas()).sum();
    Ok(SalaryDifferenceMonth {
        run_id: closed.run.id,
        month: closed.run.month.clone(),
        items,
        difference: Money::from_halalas(difference),
        insurable_wage_before: before.insurable_wage.map(Money::from_halalas),
        insurable_wage_now: now.insurable_wage.map(Money::from_halalas),
    })
}

const fn in_his_favour(kind: LineKind, before: i64, now: i64) -> i64 {
    match kind {
        LineKind::Deduction => before - now,
        LineKind::Earning | LineKind::Employer => now - before,
    }
}

/// (kind, code) → before and now of everything that moves. An amount typed in a correction stands: the pay does not move it.
fn moved(
    closed: &ClosedMonth,
    before: &Calculated,
    now: &Calculated,
) -> BTreeMap<(LineKind, String), (i64, i64)> {
    let typed = |code: &str| {
        closed.by_hand.contains(code)
            && !closed
                .lines
                .iter()
                .any(|line| line.code == code && line.quantity.is_some())
    };
    let mut sides: BTreeMap<(LineKind, String), (i64, i64)> = BTreeMap::new();
    for (calculated, is_now) in [(before, false), (now, true)] {
        for line in &calculated.lines {
            let code = line.component();
            if line.kind == LineKind::Employer || code == GOSI_EMPLOYEE || typed(code) {
                continue;
            }
            let side = sides.entry((line.kind, code.to_owned())).or_default();
            let amount = if is_now { &mut side.1 } else { &mut side.0 };
            *amount += line.amount;
        }
    }
    sides.retain(|_, (before, now)| before != now);
    sides
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{DayRules, days_line};

    #[test]
    fn the_days_of_a_payslip_are_read_back() {
        let paid = [
            PayLine {
                quantity: None,
                unit: None,
                ..days_line("BASIC", LineKind::Earning, 300_000, 30)
            },
            PayLine {
                quantity_x100: Some(150),
                ..days_line(ABSENCE, LineKind::Deduction, 300_000, 1)
            },
            days_line(WORK_DAYS_ADDED, LineKind::Earning, 300_000, 2),
            PayLine {
                rate_bp: Some(2_500),
                ..days_line(SICK_LEAVE_REDUCED, LineKind::Deduction, 300_000, 4)
            },
        ];
        let month = as_paid(full_month(300_000), &paid, 0);
        assert_eq!(month.absent_x100(), 150);
        assert_eq!(month.days_added, 2);
        assert_eq!(
            month.sick_reduced,
            vec![SickReduction {
                days: 4,
                deducted_bp: 2_500
            }]
        );
        assert_eq!(
            (month.late_minutes, month.overtime_minutes),
            (0, 0),
            "what the payslip did not count is not counted"
        );
        // 3,000.00 - 150.00 + 200.00 - 100.00, and a tenth more.
        assert_eq!(calculate(&month).net, 295_000);
        let now = calculate(&as_paid(full_month(330_000), &paid, 0));
        assert_eq!(now.net, 324_500);
    }

    /// A month of 30 days on basic pay alone, with minutes that no payslip counted.
    fn full_month(basic: i64) -> EmployeeMonth {
        EmployeeMonth {
            days_in_period: 30,
            employed_days: 30,
            days_before_joining: 0,
            basic,
            housing: 0,
            other: 0,
            recurring: Vec::new(),
            by_formula: BTreeMap::new(),
            days_wage: None,
            bases: BTreeMap::new(),
            weekly_hours: 48,
            work_days_per_week: 6,
            absent_days: 3,
            not_worked_days: 0,
            late_minutes: 40,
            unpaid_leave_days: 0,
            days_x100: None,
            paid_leave_x100: 0,
            earlier_pay: Vec::new(),
            sick_reduced: Vec::new(),
            overtime_minutes: 90,
            days_added: 0,
            days_deducted: 0,
            additions: vec![("BONUS".to_owned(), 5_000)],
            deductions: Vec::new(),
            gosi: None,
            late_rule: LateRule::default(),
            overtime_day: Default::default(),
            overtime_premium_bp: 5_000,
            minutes: Default::default(),
            rules: DayRules::default(),
        }
    }
}
