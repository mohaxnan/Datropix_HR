//! What a salary change dated in a closed month owes (T-0280 S7). `POST …/salary-changes/preview` shows it and stores nothing;
//! [`crate::salary::change`] with the `check` of that preview saves the change and what it owes.
//!
//! - **Which months.** Every month from the date on that a LOCKED run of his legal entity paid him in. Each is worked out
//!   twice from what its payslip counted, at the pay before and at the new pay; the difference is what he is owed.
//! - **What the payslip counted stays:** its days and minutes ([`as_paid`]), the day rules and the formulas of the run, the
//!   overtime hour as it was priced. Amounts that somebody typed, loans, penalties and the differences of other months do
//!   not move. A changed day of the month that a later salary settled is worked out again too ([`at_new_pay`]), and one that
//!   changes later is priced at the new pay ([`RaisedRates`]). Social insurance is not in the
//!   sum: only the wage it is counted on is named, before and now.
//! - **Overtime that was paid by hand** follows the wage too. No run pays it, so it is shown beside the sum
//!   ([`OutsideRunDifference`]) and HR pays it by hand. The days whose change HR settled outside payroll are named too
//!   (`days_settled_outside`): what they are worth more is settled there.
//! - **Before** is the pay that is recorded today, not what was paid: a month where the two differ says so, and the raise
//!   does not settle that gap.
//! - **The months that are not worked out** are named with the reason ([`NotCalculatedReason`]).
//! - **A month that an earlier raise left unpaid on purpose** ([`crate::salary_kinds`]) is named (`raise_left_unpaid`): a raise over
//!   it pays that one too, and only who saw that can save it.
//! - **Refused:** a month that is sent or approved, more than [`MAX_MONTHS`] closed months, a month that would come out
//!   lower, a formula that cannot be worked out, somebody whose last month is closed.
//!
//! The preview writes the change and rolls back, so it reads exactly what the change would leave. Saving holds the runs, works
//! it out again and is refused when anything came out another way than it was shown. Each closed month then gets a
//! correction of its payslip ([`crate::corrections::record_raise`]): the next run that pays him pays it on lines of its own
//! ([`parts_of`]), once for the change and the month (migration 0152), and who saved the change is a maker of that run. Like
//! every correction it can be taken back until a run that pays it is sent, and it keeps its month locked.
//! Rights: as [`crate::salary::change`].

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use chrono::{Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use people::pay_changes::{PayAmounts, Recorded};
use serde::Serialize;
use uuid::Uuid;

use crate::attendance_difference::{
    NotPriced, Repriced, at_new_pay, is_line_code, line_code, name_lines,
};
use crate::attendance_month::{Basis, RaisedRates};
use crate::calc::{
    Calculated, DAY_X100, EARLY_LEAVE, EmployeeMonth, LateRule, LineKind, PayLine, SHORT_HOURS,
    SICK_LEAVE_REDUCED, SickReduction, WORK_DAYS_ADDED, WORK_DAYS_DEDUCTED, calculate,
    days_x100_of, line,
};
use crate::components::{Known, known_allowances};
use crate::corrections::{
    RaisedPayslip, SalaryPartOwed, names_on, payslip_of, record_raise, standing_lines,
};
use crate::entry_ways::OutsideRunAmount;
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
/// 409 detail code (field `effective_from`, with `closed_month:<YYYY-MM>`): a salary settled a changed day of that month, and its
/// payslip does not name the sheet the day was changed on.
pub const CHANGED_DAY_UNKNOWN: &str = "CHANGED_DAY_UNKNOWN";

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
    /// Its run was locked before he was entered, and a later run paid it (T-0280 S7), at the pay of then. What the new pay adds to it
    /// is not worked out: enter it by hand.
    PaidWithLaterRun,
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
    /// The earning or the deduction; ATTENDANCE_DIFFERENCE_<year>_<month> is what later salaries settled for changed days of
    /// this month. What belongs to an earning (the days before joining) is counted in it.
    pub code: String,
    pub kind: LineKind,
    /// As the payslip of the month prints it.
    pub name_ar: String,
    pub name_en: String,
    /// At the pay that is recorded before the change. `paid_differs` of the month says when that is not what was paid.
    pub before: Money,
    /// At the new pay.
    pub now: Money,
    /// What it means for the employee: above zero in his favour.
    pub difference: Money,
}

/// Overtime of a closed month that was paid by hand, and follows the new pay too. No payroll run pays this: HR does, by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsideRunDifference {
    /// The minutes of the month itself. 0 when only hours that changed after the month was closed were paid by hand.
    pub minutes: i64,
    /// At the pay that is recorded before the change.
    pub before: Money,
    /// At the new pay.
    pub now: Money,
    /// What is still to be paid by hand; below zero when these hours are worth less now.
    pub difference: Money,
}

impl OutsideRunDifference {
    fn new(minutes: i64, before: i64, now: i64) -> Self {
        OutsideRunDifference {
            minutes,
            before: Money::from_halalas(before),
            now: Money::from_halalas(now),
            difference: Money::from_halalas(now - before),
        }
    }

    /// As a correction keeps it (migration 0155): all three or none.
    pub(crate) fn stored(
        minutes: Option<i64>,
        before: Option<i64>,
        now: Option<i64>,
    ) -> Option<Self> {
        Some(Self::new(minutes?, before?, now?))
    }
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
    /// His overtime of that month that was paid by hand, when the new pay moves it. It is not in `difference` and in no total.
    /// Not sent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside_run: Option<OutsideRunDifference>,
    /// True when the month was paid with other amounts than the pay that is recorded today gives. The raise does not settle
    /// that gap: correct the payslip for it. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub paid_differs: bool,
    /// The days of that month whose change HR settled outside payroll. The new pay does not price them again: what they are worth
    /// more is settled outside payroll too. In no sum; empty without one. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub days_settled_outside: Vec<CivilDate>,
    /// An earlier raise was agreed for that month and, on purpose, not paid for it: `difference` pays that one too. False once a later
    /// change is dated from the first of those days: the pay before is the pay of that change. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub raise_left_unpaid: bool,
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
    /// Send it back as `check` when the change is saved: what is saved is what is shown here.
    pub check: String,
    pub effective_from: CivilDate,
    /// By month; empty when the date is after his last closed month.
    pub months: Vec<SalaryDifferenceMonth>,
    /// The months from the date on, up to his last closed one, that are not worked out.
    pub not_calculated: Vec<NotCalculatedMonth>,
    /// The differences of `months` together.
    pub total: Money,
}

/// What a saved salary change owes for one closed month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RecordedSalaryDifference {
    /// The correction of the payslip of that month. The corrections of the payslip say what was paid of it;
    /// `/v1/payroll/payslip-corrections/{correction_id}/cancel` takes it back while no sent run has it.
    pub correction_id: Uuid,
    /// The closed run.
    pub run_id: Uuid,
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    /// 0 when what rose and what fell are the same, or only hours paid by hand move.
    pub difference: Money,
    /// His overtime of that month that was paid by hand, as the preview showed it. No run pays it: the run that pays the
    /// correction names it among the amounts outside it, and HR pays it by hand. Not sent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside_run: Option<OutsideRunDifference>,
    /// The days of that month whose change HR settled outside payroll. The new pay does not price them again: what they are worth
    /// more is settled outside payroll too. In no sum; empty without one. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub days_settled_outside: Vec<CivilDate>,
}

/// [`SalaryPartOwed`] of overtime, added days and whatever else is priced from the wage.
pub(crate) const DAYS_AND_HOURS: &str = "DAYS_AND_HOURS";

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
    crate::salary_kinds::check(&mut tx, &state, input, &runs, module.today()).await?;
    let months = SalaryMonths {
        employee_id,
        entity,
        runs: &runs,
    };
    // The reason is asked for when it is saved.
    let change = (input, pay, "preview");
    let (_, worked) = months
        .work_out(module, &mut tx, caller, &state, change, &mut known)
        .await?;
    tx.rollback().await?;

    let months: Vec<SalaryDifferenceMonth> =
        worked.months.into_iter().map(|month| month.shown).collect();
    let total = months
        .iter()
        .try_fold(0i64, |sum, month| {
            sum.checked_add(month.difference.halalas())
        })
        .ok_or_else(AppError::internal)?;
    Ok(EmployeeSalaryChangePreview {
        check: worked.check,
        effective_from: input.effective_from,
        months,
        not_calculated: worked.not_calculated,
        total: Money::from_halalas(total),
    })
}

/// The runs that pay a person from the month of a salary change on.
pub(crate) struct SalaryMonths<'a> {
    pub employee_id: Uuid,
    /// His legal entity.
    pub entity: Uuid,
    pub runs: &'a [PersonRun],
}

/// The new salary as it was entered, its contract part, and the reason.
type Change<'a> = (&'a EmployeeSalaryChangeInput, PayAmounts, &'a str);

/// Every closed month worked out at both pays.
struct Worked {
    months: Vec<RaisedMonth>,
    not_calculated: Vec<NotCalculatedMonth>,
    check: String,
}

/// A closed month with what it owes.
struct RaisedMonth {
    closed: ClosedMonth,
    shown: SalaryDifferenceMonth,
    /// The lines of the month at the new pay.
    right: Vec<PayLine>,
    /// What its days and hours are priced from at the new pay.
    rates: RaisedRates,
}

impl SalaryMonths<'_> {
    /// Writes the change and works out what it owes for the closed months. Every refusal comes before anything is kept.
    async fn work_out(
        &self,
        module: &Payroll,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        state: &State,
        (input, pay, reason): Change<'_>,
        known: &mut Vec<Known>,
    ) -> Result<(Recorded, Worked), AppError> {
        refuse_sent(self.runs)?;
        refuse_left(tx, self.employee_id, self.runs).await?;
        let first = month_of(input.effective_from.as_naive())?;
        let (closed, not_calculated) =
            closed_months(tx, self.employee_id, self.entity, first, self.runs).await?;
        let mut before = Vec::with_capacity(closed.len());
        for month in &closed {
            before.push(worked_out(module, tx, month).await?);
        }
        let unpaid = crate::salary_kinds::left_unpaid(tx, self.employee_id).await?;
        let recorded = write(tx, caller, state, input, pay, reason, known).await?;
        let mut months = Vec::with_capacity(closed.len());
        for (month, before) in closed.into_iter().zip(&before) {
            let mut now = worked_out(module, tx, &month).await?;
            let of_month = month.run.period_start.as_naive();
            let settled = at_new_pay(tx, self.employee_id, of_month, &now.rates)
                .await?
                .map_err(|why| match why {
                    NotPriced::Formula => formula_stopped(&month.run),
                    NotPriced::NoPayslip => cannot(
                        &month.run,
                        CHANGED_DAY_UNKNOWN,
                        "A later salary settled a changed day of this closed month, and the payslip of the month does not name the attendance sheet the day was changed on, so its new worth is not known. Date the raise after the month, and pay what it owes before that by hand.",
                    ),
                })?;
            let (mut shown, right) =
                difference_of(tx, &month, before, &now, known, &settled).await?;
            let outside = attendance::sheet::settled_outside(tx, self.employee_id, of_month);
            let outside = outside.await?.into_iter().map(CivilDate::from_naive);
            shown.days_settled_outside = outside.collect();
            let period = (of_month, month.run.period_end.as_naive());
            shown.raise_left_unpaid = unpaid.iter().any(|one| one.covers(period));
            now.rates.settled = settled
                .into_iter()
                .flat_map(|one| one.difference_ids)
                .collect();
            months.push(RaisedMonth {
                closed: month,
                shown,
                right,
                rates: now.rates,
            });
        }
        refuse_lowered(&months)?;
        let check = check_of(input, &months, &not_calculated)?;
        let worked = Worked {
            months,
            not_calculated,
            check,
        };
        Ok((recorded, worked))
    }

    /// Writes the change, and for every closed month that owes something a correction of its payslip for the next run to pay.
    /// `check` is that of the preview the caller saw: 409 `check` CHANGED when it is another now. The caller holds the runs.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record(
        &self,
        module: &Payroll,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        state: &State,
        change: Change<'_>,
        check: &str,
        known: &mut Vec<Known>,
    ) -> Result<(Recorded, Vec<RecordedSalaryDifference>), AppError> {
        let from = change.0.effective_from;
        let (recorded, worked) = self
            .work_out(module, tx, caller, state, change, known)
            .await?;
        if worked.check != check {
            return Err(conflict(
                "Something changed since you looked: look at the months again.",
                "check",
                "CHANGED",
            ));
        }
        let mut differences = Vec::with_capacity(worked.months.len());
        // Also a month where only hours that were paid by hand move: its correction owes nothing, and the answer names them.
        let moves = |m: &&RaisedMonth| !m.shown.items.is_empty() || m.shown.outside_run.is_some();
        for month in worked.months.iter().filter(moves) {
            let parts = parts_of(&month.shown.items);
            let raised = RaisedPayslip {
                run: &month.closed.run,
                employee_id: self.employee_id,
                wrong: &month.closed.lines,
                right: &month.right,
                rates: &month.rates,
                parts: &parts,
                insurable_wage_before: month.shown.insurable_wage_before,
                insurable_wage_now: month.shown.insurable_wage_now,
                outside_run: month.shown.outside_run,
            };
            let by = caller.principal.membership_id;
            let correction_id = record_raise(tx, &raised, (recorded.id, from), by).await?;
            differences.push(RecordedSalaryDifference {
                correction_id,
                run_id: month.shown.run_id,
                month: month.shown.month.clone(),
                difference: month.shown.difference,
                outside_run: month.shown.outside_run,
                days_settled_outside: month.shown.days_settled_outside.clone(),
            });
        }
        Ok((recorded, differences))
    }
}

/// One text for what is shown: the new pay and every month with its reason or its items.
fn check_of(
    input: &EmployeeSalaryChangeInput,
    months: &[RaisedMonth],
    not_calculated: &[NotCalculatedMonth],
) -> Result<String, AppError> {
    // By name: the code of a new allowance is made when it is written, so it is another one each time.
    let months: Vec<_> = months
        .iter()
        .map(|RaisedMonth { shown, .. }| {
            let mut items: Vec<_> = shown
                .items
                .iter()
                .map(|i| (i.kind, &i.name_ar, &i.name_en, i.before, i.now))
                .collect();
            items.sort();
            let wages = (shown.insurable_wage_before, shown.insurable_wage_now);
            let beside = (
                shown.outside_run,
                shown.paid_differs,
                shown.raise_left_unpaid,
                &shown.days_settled_outside,
            );
            (
                shown.run_id,
                &shown.month,
                items,
                shown.difference,
                wages,
                beside,
            )
        })
        .collect();
    let pay = [
        input.basic_salary,
        input.housing_allowance,
        input.other_allowances,
    ];
    let allowances: Vec<_> = input
        .allowances
        .iter()
        .map(|one| (one.id, &one.name_ar, &one.name_en, one.amount))
        .collect();
    let shown = serde_json::to_vec(&(
        input.effective_from,
        pay,
        allowances,
        months,
        not_calculated,
    ))
    .map_err(|_| AppError::internal())?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &shown);
    Ok(digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// The lines a run pays the difference on: one for the basic salary and one for each allowance that rose, and one for what is
/// priced from the wage (overtime, added days). What the days and minutes taken off cost more comes off that one, then off the
/// largest: a line that pays is never below zero. Together they are the difference of the month.
pub(crate) fn parts_of(items: &[SalaryDifferenceItem]) -> Vec<SalaryPartOwed> {
    let mut parts = Vec::new();
    let mut rest = 0;
    for item in items {
        let difference = item.difference.halalas();
        let fixed = item.kind == LineKind::Earning
            && item.code != OVERTIME
            && item.code != WORK_DAYS_ADDED
            && !is_line_code(&item.code);
        if fixed && difference > 0 {
            parts.push(SalaryPartOwed {
                code: item.code.clone(),
                name_ar: item.name_ar.clone(),
                name_en: item.name_en.clone(),
                amount: difference,
            });
        } else {
            rest += difference;
        }
    }
    if rest > 0 {
        parts.push(SalaryPartOwed {
            code: DAYS_AND_HOURS.to_owned(),
            name_ar: "الأيام والساعات".to_owned(),
            name_en: "Days and hours".to_owned(),
            amount: rest,
        });
    }
    let mut missing = (-rest).max(0);
    while missing > 0 {
        let Some(largest) = parts.iter_mut().max_by_key(|part| part.amount) else {
            break;
        };
        let taken = largest.amount.min(missing);
        largest.amount -= taken;
        missing -= taken;
        parts.retain(|part| part.amount > 0);
    }
    parts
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

fn refuse_lowered(months: &[RaisedMonth]) -> Result<(), AppError> {
    let lowered: Vec<&SalaryDifferenceMonth> = months
        .iter()
        .map(|month| &month.shown)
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
    // `month` is the one after the last closed month now.
    for month in crate::late_joiners::paid_later(tx, employee_id, (first, month)).await? {
        if let Some(reason) = left_out.get_mut(&month) {
            *reason = NotCalculatedReason::PaidWithLaterRun;
        }
    }
    let left_out = left_out
        .into_iter()
        .map(|(month, reason)| NotCalculatedMonth {
            month: month_text(month),
            reason,
        })
        .collect();
    Ok((closed, left_out))
}

/// 409 `effective_from` about a closed month that cannot be worked out.
fn cannot(run: &PayrollRun, code: &str, message: &str) -> AppError {
    let mut error = conflict(message, "effective_from", code);
    error.details.push(field_error(
        format!("closed_month:{}", run.month),
        run.status.db_value(),
    ));
    error
}

fn formula_stopped(run: &PayrollRun) -> AppError {
    cannot(
        run,
        FORMULA_STOPPED,
        "A formula cannot be worked out for a closed month with the data of today. Repair the data, or date the raise after it.",
    )
}

/// The month at the pay that is recorded now, with what its payslip counted, and what its days and hours are priced from.
async fn worked_out(
    module: &Payroll,
    tx: &mut TenantTx,
    closed: &ClosedMonth,
) -> Result<WorkedOut, AppError> {
    let run = &closed.run;
    let mut entries = entries_of(tx, run.id).await?;
    let employee = closed.payslip.employee_id;
    entries.extend(crate::trip_pay::carried_by(tx, run.id, employee).await?);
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
        return Err(formula_stopped(run));
    }
    let month = person.and_then(|person| person.month).ok_or_else(|| {
        cannot(
            run,
            "NOT_IN_RUN",
            "A closed month paid this person, but by today's data its run no longer covers him: two runs of one month paid him, or his pay group or legal entity was changed for that month. Put him back into that run's pay group for that month, or date the raise after it.",
        )
    })?;
    let facts = &closed.payslip.facts;
    let mut month = as_paid(
        month,
        &closed.lines,
        facts.days_x100.map_or(0, |days| days.same_day_halves),
        &facts.outside_run,
    );
    // The month held these days to its salary when it counted other days than its own (T-0288); the new pay does too.
    let window = facts.attendance.as_ref().and_then(|a| a.window.as_ref());
    month.within_the_salary = window.is_some();
    Ok(WorkedOut {
        by_hand: month.overtime_by_hand(minutes_by_hand(&facts.outside_run)),
        calculated: calculate(&month),
        rates: RaisedRates::of(&month),
    })
}

/// A closed month at one pay.
struct WorkedOut {
    calculated: Calculated,
    /// The overtime of the month that was paid by hand.
    by_hand: Option<PayLine>,
    /// What a changed day of the month is priced from.
    rates: RaisedRates,
}

/// The minutes of the month that were paid by hand. What an earlier month got later has the code of that month.
fn minutes_by_hand(outside: &[OutsideRunAmount]) -> i64 {
    outside
        .iter()
        .filter(|one| one.code == OVERTIME)
        .filter_map(|one| one.minutes)
        .sum()
}

/// `month` with the days and minutes that `paid` counted, and without what does not follow the wage.
fn as_paid(
    mut month: EmployeeMonth,
    paid: &[PayLine],
    same_day_halves: i64,
    outside: &[OutsideRunAmount],
) -> EmployeeMonth {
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
    let by_hand = outside.iter().filter(|one| one.code == OVERTIME);
    if let Some(basis) = of(OVERTIME)
        .filter_map(|line| line.overtime.as_ref())
        .chain(by_hand.filter_map(|one| one.overtime.as_ref()))
        .next()
    {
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
    before: &WorkedOut,
    now: &WorkedOut,
    known: &[Known],
    settled: &[Repriced],
) -> Result<(SalaryDifferenceMonth, Vec<PayLine>), AppError> {
    let outside_run = moved_by_hand(before.by_hand.as_ref(), now.by_hand.as_ref(), settled);
    let paid_differs = paid_differs(closed, before, known);
    let (before, now) = (&before.calculated, &now.calculated);
    let mut moved = moved(closed, before, now);
    let mut right = raised_lines(&closed.lines, now, &moved);
    let changed_days = changed_days(&closed.run.month, settled);
    right.extend(changed_days.values().map(|(_, line)| line.clone()));
    right.sort_by_key(|line| line.kind);
    let all: Vec<PayLine> = [&before.lines, &now.lines, &right]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    moved.extend(
        changed_days
            .into_iter()
            .map(|(key, (sides, _))| (key, sides)),
    );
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
    let shown = SalaryDifferenceMonth {
        run_id: closed.run.id,
        month: closed.run.month.clone(),
        items,
        difference: Money::from_halalas(difference),
        outside_run,
        paid_differs,
        days_settled_outside: Vec::new(),
        raise_left_unpaid: false,
        insurable_wage_before: before.insurable_wage.map(Money::from_halalas),
        insurable_wage_now: now.insurable_wage.map(Money::from_halalas),
    };
    Ok((shown, right))
}

/// What later salaries settled for changed days of `month`, by (kind, code): before and now, and the line of the difference
/// for the corrected payslip. Days given back and days taken stand apart.
#[allow(clippy::type_complexity)]
pub(crate) fn changed_days(
    month: &str,
    settled: &[Repriced],
) -> BTreeMap<(LineKind, String), ((i64, i64), PayLine)> {
    let code = line_code(month);
    let mut sides: BTreeMap<LineKind, (i64, i64)> = BTreeMap::new();
    for one in settled {
        let taken = one.before <= 0 && one.now <= 0;
        let (kind, sign) = if taken {
            (LineKind::Deduction, -1)
        } else {
            (LineKind::Earning, 1)
        };
        let side = sides.entry(kind).or_default();
        side.0 += sign * one.before;
        side.1 += sign * one.now;
    }
    sides.retain(|_, (before, now)| before != now);
    sides
        .into_iter()
        .map(|(kind, (before, now))| {
            let more = in_his_favour(kind, before, now);
            let on = if more > 0 {
                LineKind::Earning
            } else {
                LineKind::Deduction
            };
            let mut lines = [line(&code, on, more.abs())];
            name_lines(&mut lines);
            let [difference] = lines;
            ((kind, code.clone()), ((before, now), difference))
        })
        .collect()
}

/// `paid` with the lines of everything that moves as they are at the new pay. Each moves by its difference and no more: where
/// the data of today gives another amount than what was paid, that gap is no matter of the raise and stays.
fn raised_lines(
    paid: &[PayLine],
    now: &Calculated,
    moved: &BTreeMap<(LineKind, String), (i64, i64)>,
) -> Vec<PayLine> {
    let key = |line: &PayLine| (line.kind, line.component().to_owned());
    let mut right: Vec<PayLine> = paid
        .iter()
        .filter(|line| !moved.contains_key(&key(line)))
        .cloned()
        .collect();
    for ((kind, code), (before, after)) in moved {
        let amount = paid_of(paid, *kind, code) + after - before;
        let of = |line: &&PayLine| line.kind == *kind && line.component() == code;
        let mut lines: Vec<PayLine> = now.lines.iter().filter(of).cloned().collect();
        if lines.is_empty() {
            lines.extend(paid.iter().filter(of).take(1).cloned());
        }
        let gap = amount - lines.iter().map(|line| line.amount).sum::<i64>();
        if let Some(first) = lines.first_mut() {
            first.amount += gap;
        }
        right.extend(lines.into_iter().filter(|line| line.amount != 0));
    }
    right.sort_by_key(|line| line.kind);
    right
}

const fn in_his_favour(kind: LineKind, before: i64, now: i64) -> i64 {
    match kind {
        LineKind::Deduction => before - now,
        LineKind::Earning | LineKind::Employer => now - before,
    }
}

/// What was paid of each part, by (kind, code of the component).
fn paid_of(lines: &[PayLine], kind: LineKind, code: &str) -> i64 {
    let of = |line: &&PayLine| line.kind == kind && line.component() == code;
    lines.iter().filter(of).map(|line| line.amount).sum()
}

/// The hours of the month that were paid by hand, with those a later salary settled by hand.
fn moved_by_hand(
    before: Option<&PayLine>,
    now: Option<&PayLine>,
    settled: &[Repriced],
) -> Option<OutsideRunDifference> {
    let of_month = |line: Option<&PayLine>| line.map_or(0, |line| line.amount);
    let later = |side: fn(&Repriced) -> i64| settled.iter().map(side).sum::<i64>();
    let before = of_month(before) + later(|one| one.by_hand_before);
    let minutes = now.and_then(|line| line.quantity).unwrap_or(0);
    let now = of_month(now) + later(|one| one.by_hand_now);
    (before != now).then(|| OutsideRunDifference::new(minutes, before, now))
}

/// Whether the pay that is recorded before the change gives other amounts than the month was paid with. What is typed, and
/// what does not follow the wage, is not compared. `known` = the allowances of the company.
fn paid_differs(closed: &ClosedMonth, before: &WorkedOut, known: &[Known]) -> bool {
    let compared = |line: &&PayLine| {
        line.kind != LineKind::Employer
            && line.component() != GOSI_EMPLOYEE
            && !is_typed(closed, line.component())
    };
    let today = &before.calculated.lines;
    let other_amount = today.iter().filter(compared).any(|line| {
        let code = line.component();
        paid_of(today, line.kind, code) != paid_of(&closed.lines, line.kind, code)
    });
    // Pay that the records of today no longer have.
    let of_contract = |code: &str| {
        ["BASIC", "HOUSING", "OTHER"].contains(&code) || known.iter().any(|one| one.code == code)
    };
    let gone = closed.lines.iter().filter(compared).any(|line| {
        line.kind == LineKind::Earning
            && line.name_ar.is_none()
            && of_contract(line.component())
            && !today.iter().any(|one| one.component() == line.component())
    });
    let by_hand = before.by_hand.as_ref().map_or(0, |line| line.amount);
    let outside = closed.payslip.facts.outside_run.iter();
    let was_by_hand: i64 = outside
        .filter(|one| one.code == OVERTIME)
        .map(|one| one.amount)
        .sum();
    // After a correction nobody knows whether the hours that were paid by hand were paid again.
    let as_first_paid = closed.lines == closed.payslip.lines;
    other_amount || gone || (as_first_paid && by_hand != was_by_hand)
}

/// An amount that somebody typed in a correction, and no count of days or minutes.
fn is_typed(closed: &ClosedMonth, code: &str) -> bool {
    closed.by_hand.contains(code)
        && !closed
            .lines
            .iter()
            .any(|line| line.code == code && line.quantity.is_some())
}

/// (kind, code) → before and now of everything that moves. An amount typed in a correction stands: the pay does not move it.
fn moved(
    closed: &ClosedMonth,
    before: &Calculated,
    now: &Calculated,
) -> BTreeMap<(LineKind, String), (i64, i64)> {
    let mut sides: BTreeMap<(LineKind, String), (i64, i64)> = BTreeMap::new();
    for (calculated, is_now) in [(before, false), (now, true)] {
        for line in &calculated.lines {
            let code = line.component();
            if line.kind == LineKind::Employer || code == GOSI_EMPLOYEE || is_typed(closed, code) {
                continue;
            }
            let side = sides.entry((line.kind, code.to_owned())).or_default();
            let amount = if is_now { &mut side.1 } else { &mut side.0 };
            *amount += line.amount;
        }
    }
    // Nothing falls by more than what was paid of it.
    for ((kind, code), (before, now)) in &mut sides {
        *before = (*before).min(*now + paid_of(&closed.lines, *kind, code));
    }
    sides.retain(|_, (before, now)| before != now);
    sides
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{DayPrice, DayRules, days_line};

    fn item(code: &str, kind: LineKind, difference: i64) -> SalaryDifferenceItem {
        SalaryDifferenceItem {
            code: code.to_owned(),
            kind,
            name_ar: code.to_owned(),
            name_en: code.to_owned(),
            before: Money::ZERO,
            now: Money::ZERO,
            difference: Money::from_halalas(difference),
        }
    }

    #[test]
    fn the_parts_of_a_month_add_up_and_none_is_below_zero() {
        let parts = |items: &[SalaryDifferenceItem]| -> Vec<(String, i64)> {
            let parts = parts_of(items);
            parts.into_iter().map(|p| (p.code, p.amount)).collect()
        };
        let of = |code: &str, amount| (code.to_owned(), amount);
        let rise = [
            item("BASIC", LineKind::Earning, 120_000),
            item("HOUSING", LineKind::Earning, 30_000),
            item(OVERTIME, LineKind::Earning, 1_500),
            item(ABSENCE, LineKind::Deduction, -500),
        ];
        assert_eq!(
            parts(&rise),
            [
                of("BASIC", 120_000),
                of("HOUSING", 30_000),
                of(DAYS_AND_HOURS, 1_000)
            ]
        );
        // An allowance that was taken away and dearer absence come off the largest.
        let mixed = [
            item("BASIC", LineKind::Earning, 120_000),
            item("HOUSING", LineKind::Earning, -100_000),
            item(ABSENCE, LineKind::Deduction, -8_000),
        ];
        assert_eq!(parts(&mixed), [of("BASIC", 12_000)]);
        let nothing = [
            item("BASIC", LineKind::Earning, 5_000),
            item("HOUSING", LineKind::Earning, -5_000),
        ];
        assert!(parts(&nothing).is_empty());
    }

    #[test]
    fn a_raised_month_moves_by_the_raise_alone() {
        // Paid by data that was corrected since: absence of 100.00 that today would be 120.00.
        let paid = [
            line("BASIC", LineKind::Earning, 300_000),
            line(ABSENCE, LineKind::Deduction, 10_000),
            line("BONUS", LineKind::Earning, 5_000),
        ];
        let now = Calculated {
            lines: vec![
                line("BASIC", LineKind::Earning, 330_000),
                line(ABSENCE, LineKind::Deduction, 13_200),
            ],
            ..calculate(&full_month(0))
        };
        let moved = BTreeMap::from([
            ((LineKind::Earning, "BASIC".to_owned()), (300_000, 330_000)),
            ((LineKind::Deduction, ABSENCE.to_owned()), (12_000, 13_200)),
        ]);
        let right = raised_lines(&paid, &now, &moved);
        let amounts: BTreeMap<&str, i64> =
            right.iter().map(|l| (l.code.as_str(), l.amount)).collect();
        assert_eq!(
            amounts,
            BTreeMap::from([("BASIC", 330_000), (ABSENCE, 11_200), ("BONUS", 5_000)])
        );
    }

    #[test]
    fn the_days_of_a_payslip_are_read_back() {
        let paid = [
            PayLine {
                quantity: None,
                unit: None,
                ..days_line("BASIC", LineKind::Earning, 300_000, 30, DayPrice::default())
            },
            PayLine {
                quantity_x100: Some(150),
                ..days_line(
                    ABSENCE,
                    LineKind::Deduction,
                    300_000,
                    1,
                    DayPrice::default(),
                )
            },
            days_line(
                WORK_DAYS_ADDED,
                LineKind::Earning,
                300_000,
                2,
                DayPrice::default(),
            ),
            PayLine {
                rate_bp: Some(2_500),
                ..days_line(
                    SICK_LEAVE_REDUCED,
                    LineKind::Deduction,
                    300_000,
                    4,
                    DayPrice::default(),
                )
            },
        ];
        let month = as_paid(full_month(300_000), &paid, 0, &[]);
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
        let now = calculate(&as_paid(full_month(330_000), &paid, 0, &[]));
        assert_eq!(now.net, 324_500);
    }

    /// Two hours by hand and none in the run: the hour is priced as the payslip priced it, not by the rule of today.
    #[test]
    fn overtime_paid_by_hand_follows_the_wage() {
        let paid = [days_line(
            "BASIC",
            LineKind::Earning,
            600_000,
            30,
            DayPrice::default(),
        )];
        let mut then = full_month(600_000);
        then.overtime_minutes = 0;
        let outside = [OutsideRunAmount::of_overtime(
            then.overtime_by_hand(120).unwrap(),
        )];
        assert_eq!(minutes_by_hand(&outside), 120);
        let at = |basic| {
            let mut today = full_month(basic);
            today.overtime_premium_bp = 10_000;
            let month = as_paid(today, &paid, 0, &outside);
            assert_eq!(month.overtime_minutes, 0);
            month.overtime_by_hand(120).unwrap()
        };
        let (before, now) = (at(600_000), at(720_000));
        let moved = moved_by_hand(Some(&before), Some(&now), &[]).unwrap();
        // An hour is 25.00 and half of it again, then 30.00 and half.
        assert_eq!(
            (
                moved.minutes,
                moved.before.halalas(),
                moved.now.halalas(),
                moved.difference.halalas()
            ),
            (120, 7_500, 9_000, 1_500)
        );
        assert_eq!(moved_by_hand(Some(&now), Some(&now), &[]), None);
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
            policy_hours: None,
            absent_days: 3,
            not_worked_days: 0,
            late_minutes: 40,
            unpaid_leave_days: 0,
            days_x100: None,
            paid_leave_x100: 0,
            earlier_pay: Vec::new(),
            days_before: Vec::new(),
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
            within_the_salary: false,
        }
    }
}
