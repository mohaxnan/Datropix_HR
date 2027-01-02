//! Differences of an earlier attendance month in the salary of a later one (card T-0149 part 3, spec
//! ux/15 §7.5): a day changed after its sheet was confirmed, and HR added the change to a salary.
//!
//! - **Priced** by calculating the earlier month twice, as it was settled before and as it is with these
//!   differences, with the policy of its sheet and the wages of its own payslip. The gap is ONE line per
//!   month, [`line_code`], whose name says the month. Social insurance does not move.
//! - **Only against a payslip that used that very sheet.** A month paid from live attendance (the release
//!   before, or the source LIVE) may have counted the change already, so nothing is paid or taken: the
//!   warning [`NOT_PAID`] tells HR to settle it by hand.
//! - **After a raise** that reached back over the month, a day is priced at the new pay, which the correction of the payslip
//!   keeps ([`RaisedRates`], T-0280 S7). What salaries had settled before it, the raise itself prices again ([`at_new_pay`]).
//! - **Once.** A payslip keeps the ids of what it settled. A difference belongs to the salary HR added it to;
//!   when that run is locked without it (no contract that month), the next run takes it. No other run takes
//!   what a payslip of any run holds. "That run" is the run of the pay group that held the employee in the month HR
//!   chose (T-0250, q852-4): another group's locked or skipped month never lets a run take it early.
//! - **Against what was settled.** A day that a final settlement left out is never in what was settled before, and none that it does not take is
//!   ([`Asked::aside`], q1142-8): what was not taken is not given back.
//! - Against the employee it is taken only with the date of his written consent to exactly this amount, and only
//!   when it fits into half of the wage due; until then it waits, whole ([`crate::deduction_limit`], T-0229).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use attendance::compute::DayStatus;
use attendance::sheet::{AddedDifference, CorrectedMonth, LeaveTaken, SheetDayValue};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use tenancy::settings::SheetPolicy;
use uuid::Uuid;

use crate::attendance_month::{
    AttendanceRates, RaisedRates, deducted_minutes, late_rule_of, within_the_day,
};
use crate::calc::{
    DAY_X100, DayBasis, DayPrice, DayRules, DaysBefore, EARLY_LEAVE, EmployeeMonth, LateRule,
    PayBefore, PayLine, SHORT_HOURS, SICK_LEAVE_REDUCED, SickReduction, WHOLE_DAY_BP,
    WORK_DAYS_DEDUCTED, calculate_up_to,
};
use crate::entry_ways::OutsideRunAmount;
use crate::item_base::{ABSENCE, LATE, MISSING_PUNCH, OVERTIME, UNPAID_LEAVE};
use crate::item_switches::Switches;
use crate::payslip_pdf::{PayslipLanguage, month_name};
use crate::payslips::{CarryReason, payslips_of};
use crate::query_failed;
use crate::runs::PayrollRun;

/// Warning: a difference was added to this salary, but the month it is from was not paid from its sheet.
pub const NOT_PAID: &str = "ATTENDANCE_DIFFERENCE_NOT_PAID";

/// The line code is this and the month, so each month is an item of its own in the run and the reports.
const LINE_PREFIX: &str = "ATTENDANCE_DIFFERENCE";

/// `2026-11` → `ATTENDANCE_DIFFERENCE_2026_11`.
pub fn line_code(month: &str) -> String {
    format!("{LINE_PREFIX}_{}", month.replace('-', "_"))
}

/// A line this module writes: such a code is never entered by hand.
pub fn is_line_code(code: &str) -> bool {
    code.starts_with(LINE_PREFIX)
}

/// Names the lines of this module after their month.
pub(crate) fn name_lines(lines: &mut [PayLine]) {
    for line in lines {
        let Some(month) = line
            .code
            .strip_prefix(LINE_PREFIX)
            .and_then(|rest| rest.strip_prefix('_'))
        else {
            continue;
        };
        let month = month.replace('_', "-");
        line.name_ar = Some(format!(
            "فرق حضور {}",
            month_name(&month, PayslipLanguage::Ar)
        ));
        line.name_en = Some(format!(
            "Attendance difference, {}",
            month_name(&month, PayslipLanguage::En)
        ));
    }
}

/// The differences of one attendance month that a payslip settles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PaidDifference {
    /// `YYYY-MM`: the month of the changed days.
    pub month: String,
    /// The attendance sheet of that month.
    pub sheet_id: Uuid,
    /// Halalas; below zero = taken from the salary. 0: the change is worth nothing, and no line shows it.
    pub amount: i64,
    /// Halalas: the part for overtime when that month paid it by hand (T-0280). It is not in `amount`, and is shown with the
    /// amounts outside the run; below zero = he got more by hand than is right now. Not sent when there is none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub by_hand: i64,
    /// `/v1/time/sheet-differences/{id}`.
    pub difference_ids: Vec<Uuid>,
    /// Below zero: the date of the employee's written consent (T-0229). Not sent without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent_on: Option<CivilDate>,
}

fn is_zero(amount: &i64) -> bool {
    *amount == 0
}

/// The overtime that `differences` settle by hand.
pub(crate) fn outside_run(differences: &[PaidDifference]) -> Vec<OutsideRunAmount> {
    differences
        .iter()
        .filter(|difference| difference.by_hand != 0)
        .map(|difference| OutsideRunAmount {
            code: line_code(&difference.month),
            name_ar: format!(
                "فرق الوقت الإضافي {}",
                month_name(&difference.month, PayslipLanguage::Ar)
            ),
            name_en: format!(
                "Overtime difference, {}",
                month_name(&difference.month, PayslipLanguage::En)
            ),
            amount: difference.by_hand,
            correction: None,
            minutes: None,
            overtime: None,
            formula: None,
        })
        .collect()
}

/// A difference against the employee that this payslip does not take: it stays owed (T-0229).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WaitingDifference {
    pub difference: PaidDifference,
    /// CONSENT_MISSING, or ART_93_HALF_WAGE_CAP: it does not fit into half of the wage due. It is never split.
    pub reason: CarryReason,
}

/// What the differences of one person do, for the warnings about entries by hand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Effect {
    /// They pay overtime.
    pub overtime: bool,
    /// They pay a day back.
    pub day_given: bool,
    /// They take a day.
    pub day_taken: bool,
    /// One of them cannot be priced.
    pub not_paid: bool,
    /// They pay overtime of a month that was paid without the sheet and had overtime typed into its run (T-0288 S2d).
    pub overtime_typed_then: bool,
    /// The same for a day they take and days deducted by hand in that run.
    pub day_typed_then: bool,
}

/// What a run settles, by employee.
#[derive(Debug, Default)]
pub(crate) struct DueDifferences {
    paid: HashMap<Uuid, Vec<PaidDifference>>,
    effects: HashMap<Uuid, Effect>,
}

impl DueDifferences {
    pub(crate) fn of(&self, employee: Uuid) -> Vec<PaidDifference> {
        self.paid.get(&employee).cloned().unwrap_or_default()
    }

    pub(crate) fn effect(&self, employee: Uuid) -> Effect {
        self.effects.get(&employee).copied().unwrap_or_default()
    }

    /// (line code, amount ≥ 0) of the months whose signed amount is `wanted`.
    pub(crate) fn lines(&self, employee: Uuid, wanted: fn(i64) -> bool) -> Vec<(String, i64)> {
        self.paid
            .get(&employee)
            .into_iter()
            .flatten()
            .filter(|difference| wanted(difference.amount))
            .map(|difference| (line_code(&difference.month), difference.amount.abs()))
            .collect()
    }
}

/// What `run` settles for `employees`.
pub(crate) async fn due(
    tx: &mut TenantTx,
    run: &PayrollRun,
    employees: &[Uuid],
) -> Result<DueDifferences, AppError> {
    let month = run.period_start.as_naive();
    let mut added =
        attendance::sheet::added_differences(tx, run.legal_entity_id, month, employees).await?;
    let mut out = DueDifferences::default();
    if added.is_empty() {
        return Ok(out);
    }
    let mut held = held_elsewhere(tx, run.id, employees).await?;
    // T-0290: a final settlement that was sent has it.
    held.extend(crate::settlement_differences::claimed_of(tx, employees).await?);
    added.retain(|difference| !held.contains(&difference.id));
    let passed = passed_months(tx, run.legal_entity_id, month, &added).await?;
    added.retain(|difference| {
        difference.salary_month == month
            || passed.contains(&(difference.employee, difference.salary_month))
    });
    // One line per person and month; a month has one confirmed version in force.
    let mut groups: BTreeMap<(Uuid, NaiveDate, Uuid), Vec<AddedDifference>> = BTreeMap::new();
    for difference in added {
        groups
            .entry((difference.employee, difference.month, difference.version))
            .or_default()
            .push(difference);
    }
    if groups.is_empty() {
        return Ok(out);
    }
    let unpaid_types = leave::payroll::unpaid_type_codes(tx).await?;
    for ((employee, of_month, version), differences) in groups {
        let ids: Vec<Uuid> = differences.iter().map(|d| d.id).collect();
        let as_it_is = HashMap::new();
        let asked = Asked {
            differences: &ids,
            accepted: &as_it_is,
            aside: &[],
        };
        let priced = priced(tx, employee, of_month, version, asked, &unpaid_types).await?;
        let effect = out.effects.entry(employee).or_default();
        let Some(priced) = priced else {
            // Told in the run HR added it to; a later run does not repeat it.
            effect.not_paid |= differences.iter().any(|d| d.salary_month == month);
            continue;
        };
        let (before, after) = (&priced.before, &priced.after);
        effect.overtime |= after.overtime > before.overtime;
        effect.day_given |= after.days() < before.days();
        effect.day_taken |= after.days() > before.days();
        effect.overtime_typed_then |= priced.typed.0 && after.overtime > before.overtime;
        effect.day_typed_then |= priced.typed.1 && after.days() > before.days();
        out.paid.entry(employee).or_default().push(PaidDifference {
            month: of_month.format("%Y-%m").to_string(),
            sheet_id: differences[0].sheet,
            amount: priced.amount(),
            by_hand: priced.by_hand(),
            difference_ids: ids,
            consent_on: None,
        });
    }
    Ok(out)
}

/// One month of a person, as it was settled before some differences and with them.
pub(crate) struct Priced {
    policy: SheetPolicy,
    rates: AttendanceRates,
    price: DayPrice,
    before: Taken,
    after: Taken,
    /// [`UsedPay::typed`].
    typed: (bool, bool),
}

/// The payslip that paid the month of some differences.
#[derive(Debug, Clone)]
struct UsedPay {
    rates: AttendanceRates,
    /// The overtime typed into the run of that month.
    entered_overtime: i64,
    /// What a day of that month cost by the day basis of its run (T-0286).
    price: DayPrice,
    /// When that run, and the corrections of his payslip, took the leave; None = it was never locked.
    taken: Option<LeaveTaken>,
    /// The month was paid without the sheet (T-0288 S2d) and its run had overtime, and days deducted, by hand: HR may have typed what the
    /// sheet says too.
    typed: (bool, bool),
}

impl Priced {
    /// Halalas; below zero = taken. Without the overtime that is settled by hand.
    pub(crate) fn amount(&self) -> i64 {
        self.all() - self.by_hand()
    }

    fn all(&self) -> i64 {
        self.after.pay(&self.policy, &self.rates, self.price)
            - self.before.pay(&self.policy, &self.rates, self.price)
    }

    /// What of it is overtime that its month paid by hand.
    pub(crate) fn by_hand(&self) -> i64 {
        if !self.rates.overtime_by_hand {
            return 0;
        }
        let alone = |taken: &Taken| {
            let taken = Taken {
                overtime: taken.overtime,
                ..Taken::default()
            };
            taken.pay(&self.policy, &self.rates, self.price)
        };
        alone(&self.after) - alone(&self.before)
    }
}

/// The differences of one month to price together.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asked<'a> {
    pub differences: &'a [Uuid],
    /// The overtime that is accepted of one whose overtime still waits (T-0290).
    pub accepted: &'a HashMap<Uuid, i64>,
    /// Others of his that HR added to a salary and that nobody takes: nothing is measured against them (q1142-8). Those a sent settlement
    /// left out are never counted, also without this.
    pub aside: &'a [Uuid],
}

/// None: no payslip of that month used the confirmed `version`, so its wages are not known; or what changed is priced from a base
/// that could not be worked out for him.
pub(crate) async fn priced(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
    version: Uuid,
    asked: Asked<'_>,
    unpaid_types: &HashSet<String>,
) -> Result<Option<Priced>, AppError> {
    let Some(used) = rates_of(tx, employee, month, version, asked.differences).await? else {
        return Ok(None);
    };
    priced_at(tx, employee, version, asked, unpaid_types, used).await
}

/// [`priced`] with the payslip of that month.
async fn priced_at(
    tx: &mut TenantTx,
    employee: Uuid,
    version: Uuid,
    asked: Asked<'_>,
    unpaid_types: &HashSet<String>,
    used: UsedPay,
) -> Result<Option<Priced>, AppError> {
    let UsedPay {
        rates,
        entered_overtime,
        price,
        taken,
        typed,
    } = used;
    let mut aside = crate::settlement_differences::left_out_of(tx, employee).await?;
    aside.extend(asked.aside);
    let (differences, accepted) = (asked.differences, asked.accepted);
    let corrected =
        attendance::sheet::corrected_month(tx, version, employee, differences, accepted, &aside)
            .await?;
    let Some(mut corrected) = corrected else {
        return Ok(None);
    };
    // A day nobody judged before was paid in full, but a leave can be taken with it (T-0288 S2d, T-0293): by the run, or by a correction
    // from the data of today before the difference was opened. Today's leave while the run was never locked. `confirmed` is what the payslip
    // counted, so that leave is in it too.
    let locked_at = taken.as_ref().and_then(LeaveTaken::locked_at);
    let reopened = taken.as_ref().is_some_and(|taken| taken.reopened);
    let days = attendance::sheet::answered_days(tx, version, &[employee]).await?;
    for day in days {
        let Some(value) = corrected.after.get(&day.date) else {
            continue;
        };
        let unjudged = !corrected.confirmed.contains_key(&day.date);
        let leave = if corrected.paid_without && !reopened {
            let on = (day.date, day.date);
            let counted = leave::payroll::leave_counted(tx, employee, on, locked_at).await?;
            let taken = value.leave_alone(day.date, &counted);
            taken.and_then(|taken| taken.leave_type_code)
        } else if unjudged && (day.before.is_some() || day.leave_after().is_some()) {
            crate::unconfirmed::leave_before(tx, &day, taken.as_ref()).await?
        } else {
            None
        };
        if let Some(code) = leave {
            let leave = SheetDayValue::on_leave(&code);
            corrected.confirmed.insert(day.date, leave.clone());
            corrected.before.entry(day.date).or_insert(leave);
        }
    }
    let counted_at = if corrected.paid_without {
        locked_at
    } else {
        Some(corrected.confirmed_at)
    };
    let (lost_before, lost_after) =
        sick_shares(tx, employee, &corrected, counted_at, unpaid_types).await?;
    // Without the sick days that change, which are in `before` and `after`.
    let beside = if rates.days_count_together() {
        let settled = settled_sick_days(tx, employee, &corrected, counted_at, &rates, unpaid_types);
        rates.days_beside + settled.await?
    } else {
        rates.days_beside
    };
    // As that month was paid. A sheet confirmed before 0140 does not know what the pay group stated; his payslip does.
    let switches = Switches(rates.switches.clone());
    let policy = if corrected.switches_kept {
        corrected.policy
    } else {
        switches.over(corrected.policy)
    };
    let taken = |days: &Days, lost: &Shares| {
        let of = |only: Option<&PayBefore>| {
            let chosen = days
                .iter()
                .filter(|(day, _)| only.is_none_or(|one| one.has(**day)));
            let chosen: Days = chosen.map(|(day, value)| (*day, value.clone())).collect();
            let mut taken = Taken::of(&policy, &chosen, unpaid_types, lost);
            if !switches.absence() {
                taken.absent = 0;
            }
            taken
        };
        let mut taken = of(None);
        taken.before_month = rates.before_month.iter().map(|one| of(Some(one))).collect();
        // A whole formula can pay the eleventh hour another way than the first: with the hours typed into that run.
        if rates
            .bases
            .get(OVERTIME)
            .is_some_and(|base| base.own.is_some())
        {
            taken.overtime += entered_overtime;
        }
        taken
    };
    let mut before = taken(&corrected.before, &lost_before);
    let mut after = taken(&corrected.after, &lost_after);
    (before.beside, after.beside) = (beside.max(0), beside.max(0));
    if moves_an_unknown_base(&policy, &rates, price, &before, &after) {
        return Ok(None);
    }
    Ok(Some(Priced {
        policy,
        rates,
        price,
        before,
        after,
        typed,
    }))
}

/// Something between the two moved whose base was not worked out for that month: its worth is not known, never 0.
fn moves_an_unknown_base(
    policy: &SheetPolicy,
    rates: &AttendanceRates,
    price: DayPrice,
    before: &Taken,
    after: &Taken,
) -> bool {
    // A whole formula of overtime can work for the hours before and not for those after, or the other way round.
    let unknown_overtime = before.overtime != after.overtime
        && [before, after].into_iter().any(|taken| {
            let month = taken.month(policy, rates, price);
            month.overtime_problem(month.overtime_minutes).is_some()
        });
    if unknown_overtime {
        return true;
    }
    let minutes = |taken: &Taken, which: usize| -> i64 {
        taken.minutes.iter().map(|minutes| minutes[which]).sum()
    };
    let of_minutes = |which: usize| minutes(before, which) != minutes(after, which);
    [
        (ABSENCE, before.absent != after.absent),
        (MISSING_PUNCH, before.not_worked != after.not_worked),
        (UNPAID_LEAVE, before.unpaid_leave != after.unpaid_leave),
        (SICK_LEAVE_REDUCED, before.sick != after.sick),
        (LATE, of_minutes(0)),
        (EARLY_LEAVE, of_minutes(1)),
        (SHORT_HOURS, of_minutes(2)),
        (OVERTIME, before.overtime != after.overtime),
    ]
    .into_iter()
    .any(|(code, moved)| {
        moved
            && rates
                .bases
                .get(code)
                .is_some_and(|base| base.problem.is_some())
    })
}

/// What one changed day is worth, as a later salary would pay it now (T-0231): halalas, below zero = taken. The
/// days HR added to one salary add up to its line. With it the part that is settled by hand, 0 without one. `aside` as in [`Asked`]. None as for
/// [`priced`].
pub(crate) async fn worth(
    tx: &mut TenantTx,
    day: &attendance::sheet::OpenDay,
    aside: &[Uuid],
    unpaid_types: &HashSet<String>,
) -> Result<Option<(i64, i64)>, AppError> {
    let (employee, month, version) = (day.employee, day.month, day.version);
    let asked = Asked {
        differences: &[day.id],
        accepted: &HashMap::new(),
        aside,
    };
    let found = priced(tx, employee, month, version, asked, unpaid_types).await?;
    Ok(found.map(|priced| (priced.amount(), priced.by_hand())))
}

/// Differences of one month that a salary settled, at two pays: halalas, below zero = taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Repriced {
    pub difference_ids: Vec<Uuid>,
    /// Without the overtime that is settled by hand.
    pub before: i64,
    pub now: i64,
    /// That overtime.
    pub by_hand_before: i64,
    pub by_hand_now: i64,
}

/// Why [`at_new_pay`] cannot price a changed day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotPriced {
    /// No payslip of the month names the sheet version the day was changed on, so what it was priced from is not known.
    NoPayslip,
    /// What the day is priced from cannot be worked out.
    Formula,
}

/// What salaries settled already for changed days of `month`, at the pay that holds for it until now and at `raise`.
pub(crate) async fn at_new_pay(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
    raise: &RaisedRates,
) -> Result<Result<Vec<Repriced>, NotPriced>, AppError> {
    let settled = settled_of(tx, employee, month).await?;
    if settled.is_empty() {
        return Ok(Ok(Vec::new()));
    }
    let all: Vec<Uuid> = settled.iter().flatten().copied().collect();
    let versions = attendance::sheet::versions_of(tx, &all).await?;
    let unpaid_types = leave::payroll::unpaid_type_codes(tx).await?;
    let as_it_is = HashMap::new();
    let mut out = Vec::with_capacity(settled.len());
    for ids in settled {
        let version = ids.first().and_then(|id| versions.get(id));
        let version = *version.ok_or_else(AppError::internal)?;
        // No exception for what an earlier raise priced: this one starts from there.
        let Some(used) = rates_of(tx, employee, month, version, &[]).await? else {
            return Ok(Err(NotPriced::NoPayslip));
        };
        let new = UsedPay {
            rates: used.rates.clone().at(raise),
            ..used.clone()
        };
        let asked = Asked {
            differences: &ids,
            accepted: &as_it_is,
            aside: &[],
        };
        let before = priced_at(tx, employee, version, asked, &unpaid_types, used).await?;
        let now = priced_at(tx, employee, version, asked, &unpaid_types, new).await?;
        let (Some(before), Some(now)) = (before, now) else {
            return Ok(Err(NotPriced::Formula));
        };
        out.push(Repriced {
            difference_ids: ids,
            before: before.amount(),
            now: now.amount(),
            by_hand_before: before.by_hand(),
            by_hand_now: now.by_hand(),
        });
    }
    Ok(Ok(out))
}

/// The differences of `month` that a salary settled for good, as each payslip holds them: those of a locked run, and those an
/// earlier raise priced again, also when that run is open once more. A raise that was closed with the final settlement counts.
async fn settled_of(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
) -> Result<Vec<Vec<Uuid>>, AppError> {
    let rows: Vec<Vec<Uuid>> = sqlx::query_scalar(
        "SELECT kept.ids FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'differences') AS of(settled) \
         CROSS JOIN LATERAL (SELECT array_agg(id::uuid) AS ids, array_agg(id) AS texts \
                             FROM jsonb_array_elements_text(of.settled->'difference_ids') AS held(id)) AS kept \
         WHERE p.tenant_id = $1 AND p.employee_id = $2 AND of.settled->>'month' = $3 AND kept.ids IS NOT NULL \
           AND (r.status = 'LOCKED' OR EXISTS (SELECT 1 FROM payroll_payslip_corrections c \
                WHERE c.tenant_id = p.tenant_id AND c.employee_id = p.employee_id AND c.cancel_reason IS DISTINCT FROM 'MISTAKE' \
                  AND c.attendance_rates->'settled' ?| kept.texts)) \
         ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(month.format("%Y-%m").to_string())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which differences of a month were settled"))?;
    Ok(rows)
}

type Days = HashMap<NaiveDate, SheetDayValue>;

/// What attendance moves in one month.
#[derive(Debug, Default)]
struct Taken {
    absent: i64,
    /// Days of a missing punch, settled as not worked and deducted.
    not_worked: i64,
    unpaid_leave: i64,
    /// Sick days by the share of the wage they lose (basis points).
    sick: BTreeMap<i32, i64>,
    minutes: Vec<[i64; 3]>,
    overtime: i64,
    /// [`AttendanceRates::days_beside`] without the sick days of `sick`.
    beside: i64,
    /// The days of each of [`AttendanceRates::before_month`] alone; they are counted above too (T-0288).
    before_month: Vec<Taken>,
}

impl Taken {
    fn of(
        policy: &SheetPolicy,
        days: &Days,
        unpaid_types: &HashSet<String>,
        sick_shares: &Shares,
    ) -> Self {
        let mut taken = Taken::default();
        for (date, day) in days {
            match day.status {
                DayStatus::Absent if !day.absence_excused && !day.deduction_exempt => {
                    taken.absent += 1;
                }
                DayStatus::OnLeave if is_unpaid(day, unpaid_types) => taken.unpaid_leave += 1,
                DayStatus::OnLeave => {
                    if let Some(share) = sick_shares.get(date) {
                        *taken.sick.entry(*share).or_default() += 1;
                    }
                }
                _ => {}
            }
            taken.not_worked += i64::from(day.takes_the_day(policy));
            taken.minutes.push(deducted_minutes(policy, day));
            taken.overtime += day.overtime_accepted_minutes;
        }
        taken
    }

    fn sick_reductions(&self) -> Vec<SickReduction> {
        self.sick
            .iter()
            .map(|(share, days)| SickReduction {
                days: *days,
                deducted_bp: *share,
            })
            .collect()
    }

    fn as_days_before(&self, pay: &PayBefore, rates: &AttendanceRates) -> DaysBefore {
        let (late_minutes, minutes) =
            within_the_day(&self.minutes, rates.weekly_hours, rates.work_days_per_week);
        DaysBefore {
            pay: pay.clone(),
            absent_x100: self.absent * DAY_X100,
            unpaid_leave_x100: self.unpaid_leave * DAY_X100,
            same_day_halves: 0,
            not_worked_days: self.not_worked,
            sick_reduced: self.sick_reductions(),
            late_minutes,
            minutes,
            overtime_minutes: self.overtime,
        }
    }

    /// Days without any pay.
    fn days(&self) -> i64 {
        self.absent + self.not_worked + self.unpaid_leave
    }

    /// What a full month with these days pays: the arithmetic of every payslip.
    fn pay(&self, policy: &SheetPolicy, rates: &AttendanceRates, price: DayPrice) -> i64 {
        calculate_up_to(&self.month(policy, rates, price), rates.kept_pay()).net
    }

    fn month(
        &self,
        policy: &SheetPolicy,
        rates: &AttendanceRates,
        price: DayPrice,
    ) -> EmployeeMonth {
        EmployeeMonth {
            late_rule: late_rule_of(policy),
            ..self.days_of(rates, price)
        }
    }

    /// [`Self::month`] before it is said how late minutes are taken.
    fn days_of(&self, rates: &AttendanceRates, price: DayPrice) -> EmployeeMonth {
        let (late_minutes, minutes) =
            within_the_day(&self.minutes, rates.weekly_hours, rates.work_days_per_week);
        // A month whose pay changed inside it: its days as they were, so that a day costs here what it cost there.
        let (last, earlier) = match rates.stretches.split_last() {
            Some((last, earlier)) => (Some(last), earlier),
            None => (None, &[][..]),
        };
        let employed = last.map(|_| rates.stretches.iter().map(|one| one.days).sum());
        // By 30 days the length of the month says nothing. By the days of the calendar it is what a day is divided by, also for
        // somebody who was there for a part of it. What the month paid comes from its payslip (`fixed_pay`). One that did not keep it
        // (calculated before q1094-1) keeps the limit of a full month: all the days of somebody who was there for a part of the month,
        // and whose pay changed in it, can then give back more than they took, never less.
        let days_in_period = match price.day_basis {
            DayBasis::Days30 | DayBasis::Days24 | DayBasis::Days26 => employed.unwrap_or(30),
            DayBasis::CalendarDays => price.days_in_month,
        };
        EmployeeMonth {
            days_in_period,
            employed_days: employed.unwrap_or(days_in_period),
            days_before_joining: 0,
            paid_leave_x100: 0,
            earlier_pay: earlier
                .iter()
                .map(|one| one.as_earlier_pay(&rates.bases))
                .collect(),
            basic: rates.monthly_basic,
            housing: 0,
            other: rates.monthly_wage - rates.monthly_basic,
            recurring: Vec::new(),
            by_formula: BTreeMap::new(),
            bases: rates.bases.clone(),
            days_wage: last.map_or(rates.days_wage, |last| Some(last.days_wage)),
            weekly_hours: rates.weekly_hours,
            work_days_per_week: rates.work_days_per_week,
            policy_hours: rates.policy_hours,
            absent_days: self.absent,
            not_worked_days: self.not_worked,
            late_minutes,
            unpaid_leave_days: self.unpaid_leave,
            days_x100: None,
            sick_reduced: self.sick_reductions(),
            overtime_minutes: self.overtime,
            days_added: 0,
            // On both sides, so they cost nothing here; they only take the days of the lower pay before the others.
            days_deducted: self.beside,
            additions: Vec::new(),
            deductions: Vec::new(),
            days_before: rates
                .before_month
                .iter()
                .zip(&self.before_month)
                .map(|(pay, taken)| taken.as_days_before(pay, rates))
                .collect(),
            gosi: None,
            late_rule: LateRule::default(),
            overtime_day: rates.overtime_day,
            overtime_premium_bp: rates.overtime_premium_bp,
            minutes,
            // What the fixed pay was is the same before and after, so only the price of a day counts here.
            rules: DayRules {
                day_basis: price.day_basis,
                ..DayRules::default()
            },
            within_the_salary: false,
        }
    }
}

/// What his sick days took more as `was` than as `is` (days by the share of the wage they lose) in a month priced from `rates`, beside
/// `beside_x100` hundredths of other days without pay: in a month whose pay changed inside it each day at the pay of its own days (q1085-5).
pub(crate) fn sick_days_given_back(
    rates: &AttendanceRates,
    price: DayPrice,
    beside_x100: i64,
    was: BTreeMap<i32, i64>,
    is: BTreeMap<i32, i64>,
) -> i64 {
    let pays = |sick: BTreeMap<i32, i64>| {
        let taken = Taken {
            sick,
            beside: beside_x100 / DAY_X100,
            ..Taken::default()
        };
        let mut month = taken.days_of(rates, price);
        // What is left of a half-day leave (q1100-1).
        month.set_days_x100(0, beside_x100 % DAY_X100);
        calculate_up_to(&month, rates.kept_pay()).net
    };
    pays(is) - pays(was)
}

fn is_unpaid(day: &SheetDayValue, unpaid_types: &HashSet<String>) -> bool {
    day.leave_type_code
        .as_ref()
        .is_some_and(|code| unpaid_types.contains(code))
}

/// The share of the wage lost on each sick day below full pay.
type Shares = HashMap<NaiveDate, i32>;

/// The shares before and after, of the leave days that stand on one side only; a day that is the same leave
/// on both sides changes nothing. Before: as at the confirmation, which is what the salary of that month took,
/// also when the leave was taken back since (q525-1). After: as now.
async fn sick_shares(
    tx: &mut TenantTx,
    employee: Uuid,
    month: &CorrectedMonth,
    counted_at: Option<DateTime<Utc>>,
    unpaid_types: &HashSet<String>,
) -> Result<(Shares, Shares), AppError> {
    let on_leave = |days: &Days, date: &NaiveDate| paid_leave_on(days, date, unpaid_types);
    let days = month.before.keys().chain(month.after.keys());
    let dates: BTreeSet<NaiveDate> = days.copied().collect();
    let (mut before, mut after) = (Shares::new(), Shares::new());
    for date in dates {
        let (was, is) = (
            on_leave(&month.before, &date),
            on_leave(&month.after, &date),
        );
        if was == is {
            continue;
        }
        if let Some(code) = was {
            let lost = leave::payroll::lost_share_on(tx, employee, date, &code, counted_at).await?;
            before.insert(date, lost);
        }
        if let Some(code) = is {
            let lost = leave::payroll::lost_share_on(tx, employee, date, &code, None).await?;
            after.insert(date, lost);
        }
    }
    Ok((before, after))
}

/// The leave on `date` that is not without pay by its type: the sick year says what it costs.
fn paid_leave_on(days: &Days, date: &NaiveDate, unpaid_types: &HashSet<String>) -> Option<String> {
    days.get(date)
        .filter(|day| day.status == DayStatus::OnLeave && !is_unpaid(day, unpaid_types))
        .and_then(|day| day.leave_type_code.clone())
}

/// What the sick days without pay that stand on both sides are more than those of the confirmed version, which the payslip counted
/// (q1094-4): one that a salary added since counts, one that it gave back or that changes now does not. `counted_at`: the leave the
/// payslip counted is that of this moment. A day before the month with its own pay is counted beside its own pay, not here (T-0288).
async fn settled_sick_days(
    tx: &mut TenantTx,
    employee: Uuid,
    month: &CorrectedMonth,
    counted_at: Option<DateTime<Utc>>,
    rates: &AttendanceRates,
    unpaid_types: &HashSet<String>,
) -> Result<i64, AppError> {
    let days = month.confirmed.keys().chain(month.before.keys());
    let dates: BTreeSet<NaiveDate> = days.chain(month.after.keys()).copied().collect();
    let mut more = 0;
    for date in dates {
        if rates.before_month.iter().any(|one| one.has(date)) {
            continue;
        }
        let [counted, before, after] = [&month.confirmed, &month.before, &month.after]
            .map(|days| paid_leave_on(days, &date, unpaid_types));
        let sides = settled_sick_day(counted.as_deref(), before.as_deref(), after.as_deref());
        for (code, at, sign) in [(sides.paid, counted_at, -1), (sides.stands, None, 1)] {
            if let Some(code) = code {
                let lost = leave::payroll::lost_share_on(tx, employee, date, code, at).await?;
                more += if lost == WHOLE_DAY_BP { sign } else { 0 };
            }
        }
    }
    Ok(more)
}

/// A day whose sick leave is not the same in the confirmed version and on both sides of a change.
#[derive(Debug, Default, PartialEq, Eq)]
struct SettledSickDay<'a> {
    /// The leave that the payslip counted and that does not stand beside the change.
    paid: Option<&'a str>,
    /// The leave that an earlier salary settled and that stands beside the change.
    stands: Option<&'a str>,
}

fn settled_sick_day<'a>(
    counted: Option<&'a str>,
    before: Option<&'a str>,
    after: Option<&'a str>,
) -> SettledSickDay<'a> {
    let same = before == after;
    if same && counted == before {
        return SettledSickDay::default();
    }
    SettledSickDay {
        paid: counted,
        stands: before.filter(|_| same),
    }
}

/// The wages `differences` of `month` are priced from, when the payslip of `employee` was calculated from `version`: those of the
/// payslip, or of the last raise or correction from the data of today that stands for it. The one that prices one of `differences` itself, and every later one,
/// is left out: what it is worth more is in those corrections. The days taken off by hand beside them are those of the last correction that
/// stands, also of one that keeps no rates (q1094-3), with the same exception (q1094-5).
async fn rates_of(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
    version: Uuid,
    differences: &[Uuid],
) -> Result<Option<UsedPay>, AppError> {
    type Kept = (
        serde_json::Value,
        Option<i64>,
        Option<serde_json::Value>,
        String,
        NaiveDate,
        Json<Vec<PayLine>>,
        Option<Json<Vec<PayLine>>>,
        Option<Json<Vec<PayLine>>>,
        Uuid,
        bool,
        bool,
    );
    let found: Option<Kept> = sqlx::query_as(
        "SELECT p.facts->'attendance'->'rates', (p.facts->>'overtime_minutes')::bigint, \
                priced.attendance_rates, r.day_basis, r.period_end, p.lines, priced.right_lines, \
                (SELECT c.right_lines FROM payroll_payslip_corrections c \
                 WHERE c.tenant_id = p.tenant_id AND c.run_id = p.run_id AND c.employee_id = p.employee_id \
                   AND c.cancel_reason IS DISTINCT FROM 'MISTAKE' \
                   AND NOT EXISTS (SELECT 1 FROM payroll_payslip_corrections e \
                                   WHERE e.tenant_id = c.tenant_id AND e.run_id = c.run_id \
                                     AND e.employee_id = c.employee_id AND e.seq <= c.seq \
                                     AND e.cancel_reason IS DISTINCT FROM 'MISTAKE' \
                                     AND e.attendance_rates->'settled' ?| $5) \
                 ORDER BY c.seq DESC LIMIT 1), \
                r.id, without.sheet AND typed.overtime, without.sheet AND typed.days \
         FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         CROSS JOIN LATERAL (SELECT EXISTS (SELECT 1 FROM time_sheet_unpaid_people u WHERE u.tenant_id = p.tenant_id \
                                              AND u.version_id = $6 AND u.employee_id = p.employee_id) AS sheet) AS without \
         CROSS JOIN LATERAL (SELECT COALESCE(bool_or(e.kind = 'OVERTIME'), false) AS overtime, \
                                    COALESCE(bool_or(e.kind = 'DEDUCTION' AND e.days > 0), false) AS days \
                             FROM payroll_run_entries e WHERE e.tenant_id = p.tenant_id AND e.run_id = p.run_id \
                               AND e.employee_id = p.employee_id) AS typed \
         LEFT JOIN LATERAL (SELECT c.attendance_rates, c.right_lines FROM payroll_payslip_corrections c \
                 WHERE c.tenant_id = p.tenant_id AND c.run_id = p.run_id AND c.employee_id = p.employee_id \
                   AND c.attendance_rates IS NOT NULL AND c.cancel_reason IS DISTINCT FROM 'MISTAKE' \
                   AND NOT EXISTS (SELECT 1 FROM payroll_payslip_corrections e \
                                   WHERE e.tenant_id = c.tenant_id AND e.run_id = c.run_id \
                                     AND e.employee_id = c.employee_id AND e.seq <= c.seq \
                                     AND e.cancel_reason IS DISTINCT FROM 'MISTAKE' \
                                     AND e.attendance_rates->'settled' ?| $5) \
                 ORDER BY c.seq DESC LIMIT 1) AS priced ON true \
         WHERE p.tenant_id = $1 AND p.employee_id = $2 AND r.period_start = $3 \
           AND (p.facts->'attendance'->'sheets' @> $4 OR (r.attendance_accepted_at IS NOT NULL AND without.sheet)) \
           AND p.facts->'attendance'->'rates' IS NOT NULL \
         ORDER BY r.created_at LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(month)
    .bind(serde_json::json!([{ "version_id": version }]))
    .bind(differences.iter().map(Uuid::to_string).collect::<Vec<_>>())
    .bind(version)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the wages of an earlier payslip"))?;
    let mut taken = None;
    if let Some(found) = &found {
        let his = crate::unconfirmed::leave_taken_in(tx, found.8, &[employee]).await?;
        taken = his.into_values().next();
    }
    found
        .map(
            |(rates, entered, raise, day_basis, last, paid, priced, stands, _, overtime, days)| {
                let broken = |_: serde_json::Error| AppError::internal();
                let rates: AttendanceRates = serde_json::from_value(rates).map_err(broken)?;
                let raise: Option<RaisedRates> = raise
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(broken)?;
                let mut rates = match raise {
                    Some(raise) => rates.at(&raise),
                    None => rates,
                };
                if rates.days_count_together() {
                    let now = stands.as_ref().unwrap_or(&paid);
                    let then = priced.as_ref().unwrap_or(&paid);
                    rates.days_beside += days_off_by_hand(now) - days_off_by_hand(then);
                }
                Ok(UsedPay {
                    rates,
                    entered_overtime: entered.unwrap_or(0),
                    price: DayPrice {
                        day_basis: DayBasis::from_db(&day_basis).ok_or_else(AppError::internal)?,
                        days_in_month: (last - month).num_days() + 1,
                    },
                    taken,
                    typed: (overtime, days),
                })
            },
        )
        .transpose()
}

/// The days of `lines` that were taken off by hand.
pub(crate) fn days_off_by_hand(lines: &[PayLine]) -> i64 {
    let of_hand = |line: &&PayLine| line.code == WORK_DAYS_DEDUCTED;
    lines
        .iter()
        .filter(of_hand)
        .filter_map(|line| line.quantity)
        .sum()
}

/// The differences a payslip of another run settles.
async fn held_elsewhere(
    tx: &mut TenantTx,
    run: Uuid,
    employees: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT held.id::uuid FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'differences') AS kept(settled) \
         CROSS JOIN LATERAL jsonb_array_elements_text(kept.settled->'difference_ids') AS held(id) \
         WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) AND p.run_id <> $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(run)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the differences other runs settle"))?;
    Ok(held.into_iter().collect())
}

/// The payslips that name a difference against the employee but do not take it (T-0229): why, and the run; of
/// several runs the one of the latest month.
pub(crate) async fn held_back(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, (CarryReason, Uuid)>, AppError> {
    let rows: Vec<(Uuid, serde_json::Value, Uuid)> = sqlx::query_as(
        "SELECT held.id::uuid, kept.waiting->'reason', p.run_id FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'waiting') AS kept(waiting) \
         CROSS JOIN LATERAL jsonb_array_elements_text(kept.waiting->'difference'->'difference_ids') AS held(id) \
         WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) ORDER BY r.period_start",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which differences payslips hold back"))?;
    rows.into_iter()
        .map(|(id, reason, run)| {
            let reason = serde_json::from_value(reason).map_err(|_| AppError::internal())?;
            Ok((id, (reason, run)))
        })
        .collect()
}

/// The runs whose payslips settle differences of `employees`, by difference; a LOCKED one wins (T-0231).
pub(crate) async fn holders(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let held: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT held.id::uuid, p.run_id FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'differences') AS kept(settled) \
         CROSS JOIN LATERAL jsonb_array_elements_text(kept.settled->'difference_ids') AS held(id) \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) ORDER BY r.status = 'LOCKED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which runs settle differences"))?;
    Ok(held.into_iter().collect())
}

/// What the payslips of `run` settle, by employee (T-0244 S5: the list of a skipped month).
pub(crate) async fn paid_by_run(
    tx: &mut TenantTx,
    run: Uuid,
) -> Result<Vec<(Uuid, PaidDifference)>, AppError> {
    let rows: Vec<(Uuid, serde_json::Value)> = sqlx::query_as(
        "SELECT p.employee_id, kept.settled FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'differences') AS kept(settled) \
         WHERE p.tenant_id = $1 AND p.run_id = $2 ORDER BY p.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the differences a run settles"))?;
    rows.into_iter()
        .map(|(employee, settled)| {
            let difference = serde_json::from_value(settled).map_err(|_| AppError::internal())?;
            Ok((employee, difference))
        })
        .collect()
}

/// How many differences the payslips of `run` settle (T-0231).
pub(crate) async fn held_by_run(tx: &mut TenantTx, run: Uuid) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT count(*) FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'differences') AS kept(settled) \
         CROSS JOIN LATERAL jsonb_array_elements_text(kept.settled->'difference_ids') AS held(id) \
         WHERE p.tenant_id = $1 AND p.run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count the differences of a run"))
}

/// (employee, salary month) of `added` whose month before `month` has passed for that employee: the run of the pay
/// group that held him in THAT month is locked, or skipped (T-0244 S5: a skipped month pays nothing, so what HR added
/// to it waits for the next run like a month that was locked without it). Another group's locked or skipped run of
/// the month says nothing about him (q852-4, [`crate::pay_groups::employee_groups_at`]).
async fn passed_months(
    tx: &mut TenantTx,
    entity: Uuid,
    month: NaiveDate,
    added: &[AddedDifference],
) -> Result<HashSet<(Uuid, NaiveDate)>, AppError> {
    let mut asked: BTreeMap<NaiveDate, BTreeSet<Uuid>> = BTreeMap::new();
    for difference in added {
        if difference.salary_month < month {
            asked
                .entry(difference.salary_month)
                .or_default()
                .insert(difference.employee);
        }
    }
    let mut passed = HashSet::new();
    if asked.is_empty() {
        return Ok(passed);
    }
    let closed: Vec<(NaiveDate, Uuid)> = sqlx::query_as(
        "SELECT period_start, pay_group_id FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 \
         AND status IN ('LOCKED', 'SKIPPED') AND period_start < $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read locked payroll months"))?;
    let closed: HashSet<(NaiveDate, Uuid)> = closed.into_iter().collect();
    for (salary_month, employees) in asked {
        if !closed.iter().any(|(start, _)| *start == salary_month) {
            continue;
        }
        let employees: Vec<Uuid> = employees.into_iter().collect();
        let groups =
            crate::pay_groups::employee_groups_at(tx, entity, salary_month, &employees).await?;
        for (employee, group) in groups {
            if closed.contains(&(salary_month, group)) {
                passed.insert((employee, salary_month));
            }
        }
    }
    Ok(passed)
}

/// Tells everybody whose payslip in the locked `run` settles a difference, once per attendance month:
/// now it is in his salary. So nobody is told of a difference that is only overtime by hand: his salary has nothing of it, and
/// nothing here knows whether it was handed over; the payslip shows it. No amount, no day and no reason is part of the notice. It names
/// the payslip only when he can open it `today` (T-0280).
pub(crate) async fn notify(tx: &mut TenantTx, run: Uuid, today: NaiveDate) -> Result<(), AppError> {
    let payslips = payslips_of(tx, run, None).await?;
    let settled: Vec<(Uuid, &PaidDifference)> = payslips
        .iter()
        .filter_map(|payslip| Some((payslip.employee_id, payslip.facts.attendance.as_ref()?)))
        .flat_map(|(employee, kept)| kept.differences.iter().map(move |d| (employee, d)))
        .filter(|(_, difference)| difference.amount != 0)
        .collect();
    if settled.is_empty() {
        return Ok(());
    }
    let shown = !crate::pay_group_settings::shown_runs(tx, &[run], today)
        .await?
        .is_empty();
    let employees: Vec<Uuid> = settled.iter().map(|(employee, _)| *employee).collect();
    let memberships = people::directory::memberships_of(tx, &employees).await?;
    for (employee, difference) in settled {
        let Some(membership) = memberships.get(&employee) else {
            continue;
        };
        let notice = alerts::Notice::new(
            alerts::NotificationKind::AttendanceDifferenceAdded,
            alerts::EntityType::AttendanceSheet,
            difference.sheet_id,
        )
        .about(Some(employee))
        .with(alerts::NotificationParams {
            period: Some(difference.month.clone()),
            state: (!shown).then(|| crate::receipts::ASK_HR.to_owned()),
            ..alerts::NotificationParams::default()
        })
        .once_per(run.simple().to_string());
        alerts::notify(tx, &notice, &[*membership]).await?;
    }
    Ok(())
}

/// What days and hours of an earlier month are worth, for [`crate::saved_amounts`].
#[cfg(test)]
pub(crate) fn saved_examples() -> Vec<String> {
    use crate::calc::WageStretch;
    use crate::saved_amounts::base_of;
    let policy =
        crate::attendance_month::tests::policy(tenancy::settings::SheetDeductionRule::MinuteRate);
    let stretch = |days, monthly_wage| WageStretch {
        days,
        monthly_wage,
        days_wage: monthly_wage,
        monthly_basic: monthly_wage - 260_352,
    };
    let plain = AttendanceRates {
        monthly_wage: 1_001_489,
        days_wage: None,
        monthly_basic: 741_137,
        weekly_hours: 48,
        work_days_per_week: 6,
        policy_hours: None,
        overtime_day: Default::default(),
        overtime_premium_bp: crate::calc::LEGAL_OVERTIME_PREMIUM_BP,
        bases: BTreeMap::new(),
        switches: BTreeMap::new(),
        stretches: Vec::new(),
        days_beside: 0,
        before_month: Vec::new(),
        fixed_pay: None,
        all_taken_at: None,
        overtime_by_hand: false,
    };
    // A month of 31 days.
    let price = DayPrice {
        day_basis: DayBasis::Days30,
        days_in_month: 31,
    };
    let mut rows = Vec::new();
    for (name, rates) in [
        ("full wage", plain.clone()),
        (
            "base",
            AttendanceRates {
                bases: BTreeMap::from([(ABSENCE.to_owned(), base_of(7_000))]),
                ..plain.clone()
            },
        ),
        (
            "raise",
            AttendanceRates {
                stretches: vec![stretch(30, 860_353), stretch(1, 1_001_489)],
                ..plain.clone()
            },
        ),
        (
            "joiner with a raise",
            AttendanceRates {
                stretches: vec![stretch(9, 860_353), stretch(7, 1_001_489)],
                ..plain
            },
        ),
    ] {
        let days = |absent, unpaid_leave| Taken {
            absent,
            unpaid_leave,
            ..Taken::default()
        };
        for (what, taken) in [
            ("absent 1", days(1, 0)),
            ("absent 5 unpaid 3", days(5, 3)),
            // All the days of the joiner.
            ("absent 16", days(16, 0)),
            ("absent 31", days(31, 0)),
            (
                "sick 4",
                Taken {
                    sick: BTreeMap::from([(2_500, 3), (10_000, 1)]),
                    ..Taken::default()
                },
            ),
            (
                "minutes",
                Taken {
                    minutes: vec![[95, 20, 15]],
                    overtime: 155,
                    ..Taken::default()
                },
            ),
        ] {
            let worth =
                taken.pay(&policy, &rates, price) - Taken::default().pay(&policy, &rates, price);
            rows.push(format!("difference {name} {what} = {worth}"));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use tenancy::settings::{OvertimeDayRule, SheetDeductionRule};

    use super::*;
    use crate::attendance_month::tests::{day, policy};
    use crate::calc::{LineKind, line};

    /// 5 000 basic + 1 000 housing, 40 hours over 5 days: a day = 200.00, an hour = 25.00.
    const RATES: AttendanceRates = AttendanceRates {
        monthly_wage: 600_000,
        days_wage: None,
        monthly_basic: 500_000,
        weekly_hours: 40,
        work_days_per_week: 5,
        policy_hours: None,
        overtime_day: OvertimeDayRule::EightOrContract,
        overtime_premium_bp: crate::calc::LEGAL_OVERTIME_PREMIUM_BP,
        bases: BTreeMap::new(),
        switches: BTreeMap::new(),
        stretches: Vec::new(),
        days_beside: 0,
        before_month: Vec::new(),
        fixed_pay: None,
        all_taken_at: None,
        overtime_by_hand: false,
    };

    fn pay(days: &[SheetDayValue]) -> i64 {
        let days: Days = days
            .iter()
            .enumerate()
            .map(|(n, day)| {
                let date = NaiveDate::from_ymd_opt(2026, 11, u32::try_from(n).unwrap() + 1);
                (date.unwrap(), day.clone())
            })
            .collect();
        let unpaid = HashSet::from(["unpaid".to_owned()]);
        let policy = policy(SheetDeductionRule::MinuteRate);
        Taken::of(&policy, &days, &unpaid, &HashMap::new()).pay(
            &policy,
            &RATES,
            DayPrice::default(),
        )
    }

    /// T-0285: 70 minutes late, 30 of them free, given back in a month that took them at 12 hours a day: 6 000 / 30 / 12 x 40/60, not 16.67.
    #[test]
    fn a_difference_is_priced_with_the_hour_policy_of_its_month() {
        let rates = AttendanceRates {
            policy_hours: Some(12),
            ..RATES
        };
        // As the payslip keeps it.
        let kept = serde_json::from_value(serde_json::to_value(&rates).unwrap()).unwrap();
        assert_eq!(rates, kept);
        let policy = policy(SheetDeductionRule::MinuteRate);
        let late = Taken {
            minutes: vec![[70, 0, 0]],
            ..Taken::default()
        };
        let gap = |rates| {
            Taken::default().pay(&policy, rates, DayPrice::default())
                - late.pay(&policy, rates, DayPrice::default())
        };
        assert_eq!((gap(&kept), gap(&RATES)), (1_111, 1_667));
    }

    /// T-0286: a day given back is what the run of its month took, by the days of the calendar: 6 000 / 31 = 193.55, and in 28 days
    /// not more than 200.00. The same when his pay changed there, also for somebody who joined inside the month.
    #[test]
    fn a_difference_is_priced_with_the_day_basis_of_its_month() {
        use crate::calc::WageStretch;
        let policy = policy(SheetDeductionRule::MinuteRate);
        let gap = |rates: &AttendanceRates, days_in_month: i64| {
            let price = DayPrice {
                day_basis: DayBasis::CalendarDays,
                days_in_month,
            };
            let absent = Taken {
                absent: 1,
                ..Taken::default()
            };
            Taken::default().pay(&policy, rates, price) - absent.pay(&policy, rates, price)
        };
        assert_eq!((gap(&RATES, 31), gap(&RATES, 28)), (19_355, 20_000));
        // Joined on the 16th, 6 000 for ten days and 9 000 for the last six.
        let stretch = |days: i64, wage: i64| WageStretch {
            days,
            monthly_wage: wage,
            days_wage: wage,
            monthly_basic: wage,
        };
        let changed = AttendanceRates {
            monthly_wage: 900_000,
            monthly_basic: 900_000,
            stretches: vec![stretch(10, 600_000), stretch(6, 900_000)],
            ..RATES
        };
        assert_eq!(gap(&changed, 31), 19_355);
    }

    /// A month priced from the basic salary: a day given back is the 166.67 that were taken, not the 200.00 of the full wage.
    #[test]
    fn a_difference_is_priced_from_the_base_of_its_month() {
        use crate::formula::{Exact, Sentence};
        use crate::item_base::ItemBase;
        use crate::item_rules::LineFormula;
        let base = ItemBase {
            monthly: Exact::whole(5_000),
            rule: LineFormula {
                sentence: Sentence {
                    ar: String::new(),
                    en: String::new(),
                },
                values: Vec::new(),
                raised_to: None,
                lowered_to: None,
            },
            problem: None,
            own: None,
            fixed: None,
        };
        let rates = AttendanceRates {
            bases: BTreeMap::from([(ABSENCE.to_owned(), base)]),
            ..RATES
        };
        // As the payslip keeps it.
        let kept = serde_json::from_value(serde_json::to_value(&rates).unwrap()).unwrap();
        assert_eq!(rates, kept);
        let taken = |status: DayStatus| {
            let days = Days::from([(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(), day(status))]);
            let policy = policy(SheetDeductionRule::MinuteRate);
            Taken::of(&policy, &days, &HashSet::new(), &HashMap::new()).pay(
                &policy,
                &kept,
                DayPrice::default(),
            )
        };
        let gap = taken(DayStatus::Present) - taken(DayStatus::Absent);
        assert_eq!(gap, 16_667);

        // q1077-12: an allowance of the formula has another name now: the price is the same. Another amount is another price.
        let mut renamed = rates.clone();
        let mut dearer = rates.clone();
        if let Some(base) = renamed.bases.get_mut(ABSENCE) {
            base.rule.sentence.en = "(Basic salary + Renamed) / 30".to_owned();
        }
        if let Some(base) = dearer.bases.get_mut(ABSENCE) {
            base.monthly = Exact::whole(5_001);
        }
        assert!(rates != renamed && rates.prices_as(&renamed));
        assert!(!rates.prices_as(&dearer) && !rates.prices_as(&RATES));
        let hour = AttendanceRates {
            monthly_wage: 600_001,
            ..rates.clone()
        };
        assert!(!rates.prices_as(&hour));

        // The same base, not worked out for him: an absence that moves has no known worth, anything else has.
        let mut unknown = rates.clone();
        if let Some(base) = unknown.bases.get_mut(ABSENCE) {
            base.problem = Some(crate::formula::LineProblem::DividedByZero);
        }
        let (none, one) = (
            Taken::default(),
            Taken {
                absent: 1,
                ..Taken::default()
            },
        );
        let late = Taken {
            minutes: vec![[40, 0, 0]],
            ..Taken::default()
        };
        let policy = policy(SheetDeductionRule::MinuteRate);
        let moves = |rates: &AttendanceRates, before: &Taken, after: &Taken| {
            moves_an_unknown_base(&policy, rates, DayPrice::default(), before, after)
        };
        assert!(moves(&unknown, &one, &none));
        assert!(!moves(&unknown, &late, &none));
        assert!(!moves(&rates, &one, &none));
    }

    /// 6 000.00 and 9 000.00 from the 16th, sixteen absent days: the last one cost a day of the higher pay, and it is given back at
    /// that; the next one at a day of the lower. Overtime that comes later is at the days that give the most.
    #[test]
    fn a_day_of_a_month_with_a_raise_is_given_back_as_it_was_taken() {
        use crate::calc::WageStretch;
        let stretch = |days: i64, wage: i64| WageStretch {
            days,
            monthly_wage: wage,
            days_wage: wage,
            monthly_basic: wage,
        };
        // The payslip knew one pay and no day beside; the raise brings both.
        let raise = RaisedRates {
            monthly_wage: 900_000,
            days_wage: Some(600_000),
            monthly_basic: 900_000,
            bases: BTreeMap::new(),
            stretches: vec![stretch(15, 600_000), stretch(15, 900_000)],
            days_beside: 15,
            before_month: Vec::new(),
            fixed_pay: None,
            all_taken_at: None,
            settled: Vec::new(),
        };
        assert_eq!(RATES.at(&raise).days_beside, 15);
        for stretches in [
            vec![stretch(15, 600_000), stretch(15, 900_000)],
            vec![stretch(15, 900_000), stretch(15, 600_000)],
        ] {
            let last = stretches[1].monthly_wage;
            let rates = AttendanceRates {
                monthly_wage: last,
                monthly_basic: last,
                days_wage: Some(618_750),
                stretches,
                ..RATES
            };
            let kept: AttendanceRates =
                serde_json::from_value(serde_json::to_value(&rates).unwrap()).unwrap();
            assert_eq!(rates, kept);
            let policy = policy(SheetDeductionRule::MinuteRate);
            let pays = |absent: i64, overtime: i64| {
                let taken = Taken {
                    absent,
                    overtime,
                    ..Taken::default()
                };
                taken.pay(&policy, &kept, DayPrice::default())
            };
            assert_eq!(pays(15, 0) - pays(16, 0), 30_000);
            assert_eq!(pays(14, 0) - pays(15, 0), 20_000);
            assert_eq!(pays(0, 0) - pays(1, 0), 20_000);
            assert_eq!(pays(0, 60) - pays(0, 0), 5_625);
            // Fifteen days taken off by hand used up the lower pay: one absence beside them cost 300.00 and comes back so.
            let beside = |absent: i64| {
                let taken = Taken {
                    absent,
                    beside: 15,
                    ..Taken::default()
                };
                taken.pay(&policy, &kept, DayPrice::default())
            };
            assert_eq!(beside(0) - beside(1), 30_000);
        }
    }

    /// What the payslip of `month` keeps of its pay, as the run writes it.
    fn kept_of(month: &EmployeeMonth) -> AttendanceRates {
        let rates = AttendanceRates {
            monthly_wage: month.monthly_wage(),
            days_wage: month.kept_days_wage(),
            monthly_basic: month.basic,
            weekly_hours: month.weekly_hours,
            work_days_per_week: month.work_days_per_week,
            stretches: month.wage_stretches(),
            days_beside: month.unpaid_beside_the_sheet(),
            fixed_pay: month.kept_fixed_pay(),
            all_taken_at: month.days_that_take_all(),
            ..RATES
        };
        serde_json::from_value(serde_json::to_value(&rates).unwrap()).unwrap()
    }

    /// Joined on the 16th of a month of 31 days: 6 000 for nine days, 9 000 for seven, and an allowance of 1 000 for which a formula
    /// gives `now` in this month.
    fn joiner_with_a_raise(now: i64) -> EmployeeMonth {
        use crate::calc::{ByFormula, EarlierPay};
        let mut month = crate::saved_amounts::person(31, 15, 16);
        (month.basic, month.housing, month.other) = (900_000, 0, 0);
        month.recurring = vec![("MEAL".to_owned(), 100_000)];
        let rule = crate::saved_amounts::base_of(0).rule;
        let full = 100_000;
        month
            .by_formula
            .insert("MEAL".to_owned(), ByFormula::Pays { now, full, rule });
        // A day is priced without an allowance that pays nothing for it.
        month.days_wage = (now == 0).then_some(900_000);
        let mut then = month.clone();
        then.basic = 600_000;
        then.days_wage = (now == 0).then_some(600_000);
        month.earlier_pay = vec![EarlierPay::of(&then, 9)];
        month
    }

    /// q1085-3 and q1094-1: what all his days took comes back, to the halala: 16 days at a thirtieth when the allowance is paid whole, and
    /// where that is more than the month paid, what it paid.
    #[test]
    fn a_joiner_with_a_raise_gets_back_what_his_days_took() {
        let policy = policy(SheetDeductionRule::MinuteRate);
        for (now, paid, took) in [
            // (6 000 x 9 + 9 000 x 7) / 31 + 1 000 = 4 774.19; (7 000 x 9 + 10 000 x 7) / 30 = 4 433.33.
            (100_000, 477_419, 443_333),
            // 3 774.19; (6 000 x 9 + 9 000 x 7) / 30 would be 3 900.00.
            (0, 377_419, 377_419),
        ] {
            let mut month = joiner_with_a_raise(now);
            month.absent_days = 16;
            let rates = kept_of(&month);
            assert_eq!(rates.fixed_pay, Some(paid));
            let result = crate::calc::calculate(&month);
            assert_eq!((result.gross, result.deductions), (paid, took));
            let price = month.day_price();
            let with = |absent: i64| Taken {
                absent,
                ..Taken::default()
            };
            let worth = |absent: i64| with(absent).pay(&policy, &rates, price);
            assert_eq!(worth(0) - worth(16), took);
            assert_eq!((worth(0) - worth(5)) + (worth(5) - worth(16)), took);
        }
        // A payslip from before the field keeps its limit of a full month.
        let mut month = joiner_with_a_raise(0);
        month.absent_days = 16;
        let rates = AttendanceRates {
            fixed_pay: None,
            all_taken_at: None,
            ..kept_of(&month)
        };
        let pays = |absent: i64| {
            let taken = Taken {
                absent,
                ..Taken::default()
            };
            taken.pay(&policy, &rates, month.day_price())
        };
        assert_eq!(pays(0) - pays(16), 390_000);
    }

    /// q1134-1: paid 16 days of 30 for 14 days of February, his fourteen days of absence took all of it, and all of it comes back; given
    /// back one by one, the first also gives what was above his days.
    #[test]
    fn a_part_month_by_parts_gives_back_all_that_was_taken() {
        use crate::calc::{DayRules, Proration, WorkedDays};
        let mut month = crate::saved_amounts::person(28, 14, 14);
        (month.basic, month.housing, month.other) = (930_000, 0, 0);
        month.recurring = Vec::new();
        month.rules = DayRules {
            proration: Proration::ByParts,
            worked_days: WorkedDays::fixed(30),
            ..DayRules::default()
        };
        month.absent_days = 14;
        let rates = kept_of(&month);
        assert_eq!(
            (rates.fixed_pay, rates.all_taken_at),
            (Some(496_000), Some(14))
        );
        assert_eq!(crate::calc::calculate(&month).net, 0);
        let policy = policy(SheetDeductionRule::MinuteRate);
        let pays = |absent: i64| {
            let taken = Taken {
                absent,
                ..Taken::default()
            };
            taken.pay(&policy, &rates, month.day_price())
        };
        assert_eq!(pays(0) - pays(14), 496_000);
        assert_eq!(pays(13) - pays(14), 93_000);
        assert_eq!(pays(12) - pays(13), 31_000);
    }

    /// q1094-2: ten days absent and six taken off by hand, no allowance. Together they took all of 3 774.19. Without the absence the six
    /// days are on the lower pay, 6 x 200.00 = 1 200.00, so 2 574.19 comes back: his payslip and the difference are then what a month
    /// without the absence had paid. Not knowing the six days, 2 100.00 came back.
    #[test]
    fn days_taken_off_by_hand_stand_beside_the_days_given_back() {
        let mut month = joiner_with_a_raise(0);
        (month.absent_days, month.days_deducted) = (10, 6);
        let result = crate::calc::calculate(&month);
        assert_eq!(result.deductions, 377_419);
        let absence = result.lines.iter().find(|line| line.code == ABSENCE);
        assert_eq!(absence.unwrap().amount, 231_169);
        let rates = kept_of(&month);
        assert_eq!(rates.days_beside, 6);
        let policy = policy(SheetDeductionRule::MinuteRate);
        let pays = |absent: i64| {
            let taken = Taken {
                absent,
                beside: rates.days_beside,
                ..Taken::default()
            };
            taken.pay(&policy, &rates, month.day_price())
        };
        assert_eq!(pays(0) - pays(10), 257_419);
        month.absent_days = 0;
        let without = crate::calc::calculate(&month);
        assert_eq!(without.net - result.net, 257_419);
    }

    /// q1094-3: a correction takes the six days by hand away, before or after a salary gives the ten absences back. Payslip, correction and
    /// difference are the month without either, 3,774.19, and were 4,248.38.
    #[test]
    fn days_by_hand_taken_away_by_a_correction_are_not_given_back_twice() {
        let policy = policy(SheetDeductionRule::MinuteRate);
        let month = |absent: i64, by_hand: i64| {
            let mut month = joiner_with_a_raise(0);
            (month.absent_days, month.days_deducted) = (absent, by_hand);
            month
        };
        let worth = |rates: &AttendanceRates| {
            let pays = |absent: i64| {
                let taken = Taken {
                    absent,
                    beside: rates.days_beside,
                    ..Taken::default()
                };
                taken.pay(&policy, rates, month(0, 0).day_price())
            };
            pays(0) - pays(10)
        };
        let net = |month: &EmployeeMonth| crate::calc::calculate(month).net;
        let (paid, corrected) = (month(10, 6), month(10, 0));
        assert_eq!((net(&paid), net(&month(0, 0))), (0, 377_419));
        let correction = net(&corrected) - net(&paid);
        assert_eq!(correction, 167_419);
        let at_first = kept_of(&paid);
        let after = at_first.clone().at(&RaisedRates::of(&corrected));
        // The correction first: the day has the price beside no day by hand.
        assert_eq!(worth(&after), 210_000);
        assert_eq!(net(&paid) + correction + worth(&after), 377_419);
        // The difference first: the correction pays what it is worth less since, as for every settled day.
        let settled = worth(&at_first);
        assert_eq!(settled, 257_419);
        let again = worth(&after) - settled;
        assert_eq!(net(&paid) + settled + correction + again, 377_419);
        // The other way round: six days by hand that only the correction takes.
        let (paid, corrected) = (month(10, 0), month(10, 6));
        let after = kept_of(&paid).at(&RaisedRates::of(&corrected));
        assert_eq!(worth(&after), 257_419);
        assert_eq!(net(&corrected) + worth(&after), net(&month(0, 6)));
    }

    /// q1094-4: nine days at 6,000.00, the rest at 9,000.00 and nine days by hand. An unpaid sick day that a salary added later took 300.00,
    /// and it gives 300.00 when it is taken back: the payslip did not count it, so the nine days stay beside it.
    #[test]
    fn a_sick_day_that_was_added_later_gives_back_what_it_took() {
        let mut month = crate::saved_amounts::person(30, 0, 30);
        (month.basic, month.housing, month.other) = (900_000, 0, 0);
        month.recurring.clear();
        let mut then = month.clone();
        then.basic = 600_000;
        month.earlier_pay = vec![crate::calc::EarlierPay::of(&then, 9)];
        month.days_deducted = 9;
        let rates = kept_of(&month);
        let policy = policy(SheetDeductionRule::MinuteRate);
        let pays = |sick: i64, beside: i64| {
            let taken = Taken {
                sick: BTreeMap::from([(WHOLE_DAY_BP, sick)]),
                beside,
                ..Taken::default()
            };
            taken.pay(&policy, &rates, month.day_price())
        };
        // Neither when it is added nor when it is taken back does the payslip have the day, and no other stands beside it.
        for (counted, before, after) in [(None, None, Some("sick")), (None, Some("sick"), None)] {
            let none = SettledSickDay::default();
            assert_eq!(settled_sick_day(counted, before, after), none);
        }
        assert_eq!(rates.days_beside, 9);
        assert_eq!(pays(0, 9) - pays(1, 9), 30_000);
    }

    /// Which sick days stand beside a change, by what the payslip counted and what salaries settled since.
    #[test]
    fn settled_sick_days_stand_on_both_sides() {
        let day = |paid, stands| SettledSickDay { paid, stands };
        let sick = Some("sick");
        for (counted, before, after, found) in [
            (sick, sick, sick, day(None, None)),
            // It changes now: on one side only.
            (sick, sick, None, day(sick, None)),
            // A salary gave it back, or added it, and another day changes now.
            (sick, None, None, day(sick, None)),
            (None, sick, sick, day(None, sick)),
            // Given back, and it comes again.
            (sick, None, sick, day(sick, None)),
            (sick, Some("other"), Some("other"), day(sick, Some("other"))),
        ] {
            assert_eq!(
                settled_sick_day(counted, before, after),
                found,
                "{counted:?} {before:?} {after:?}"
            );
        }
    }

    /// Every day given back, in any order and in any number of steps, gives what it took: the payslip and its differences add up to what a
    /// month without these days had paid. So with nothing else taken off, they give back exactly what was taken.
    #[test]
    fn days_given_back_in_steps_give_exactly_what_they_took() {
        use crate::calc::{ByFormula, EarlierPay};
        let mut seed = 20_270_102_u64;
        let mut below = |n: i64| -> i64 {
            // splitmix64
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            i64::try_from((z ^ (z >> 31)) % n.unsigned_abs()).unwrap()
        };
        let policy = policy(SheetDeductionRule::MinuteRate);
        for round in 0..20_000 {
            let days = 28 + below(4);
            let before = below(days - 2);
            let employed = 2 + below(days - before - 1);
            let mut month = crate::saved_amounts::person(days, before, employed);
            month.basic = 200_000 + below(3_000_000);
            month.rules.day_basis = [
                DayBasis::Days30,
                DayBasis::CalendarDays,
                DayBasis::Days24,
                DayBasis::Days26,
            ][usize::try_from(below(4)).unwrap()];
            let formula = |month: &mut EmployeeMonth, full: i64, now: i64| {
                let rule = crate::saved_amounts::base_of(0).rule;
                let pays = ByFormula::Pays { now, full, rule };
                month.by_formula.insert("TRANSPORT".to_owned(), pays);
            };
            let by_formula = below(2) == 0;
            if by_formula {
                formula(&mut month, 41_700, below(41_701));
            }
            let mut earlier = Vec::new();
            // Without a change of pay only a chosen day basis has the limit.
            let changes = match month.rules.day_basis {
                DayBasis::Days30 => 1 + below(2),
                _ => below(3),
            };
            for _ in 0..changes {
                let mut then = month.clone();
                then.basic = 200_000 + below(3_000_000);
                if by_formula {
                    formula(&mut then, 30_000, below(30_001));
                }
                earlier.push(EarlierPay::of(
                    &then,
                    (1 + below(employed / 2)).min(employed / 2),
                ));
            }
            month.set_earlier_pay(earlier);
            month.days_deducted = below(3).min(employed);
            let mut left = [0_i64; 3];
            for _ in 0..below(employed - month.days_deducted + 1) {
                left[usize::try_from(below(3)).unwrap()] += 1;
            }
            [
                month.absent_days,
                month.not_worked_days,
                month.unpaid_leave_days,
            ] = left;
            let rates = kept_of(&month);
            let paid = crate::calc::calculate(&month);
            let worth = |left: [i64; 3]| {
                let taken = Taken {
                    absent: left[0],
                    not_worked: left[1],
                    unpaid_leave: left[2],
                    beside: rates.days_beside,
                    ..Taken::default()
                };
                taken.pay(&policy, &rates, month.day_price())
            };
            let mut given = 0;
            while left != [0; 3] {
                let then = left;
                for which in &mut left {
                    *which -= below(*which + 1);
                }
                given += worth(left) - worth(then);
            }
            let mut without = month.clone();
            (
                without.absent_days,
                without.not_worked_days,
                without.unpaid_leave_days,
            ) = (0, 0, 0);
            let without = crate::calc::calculate(&without);
            assert_eq!(given, without.net - paid.net, "{round}: {month:?}");
            if month.days_deducted == 0 {
                assert_eq!(given, paid.deductions, "{round}: {month:?}");
            }
        }
    }

    /// An absence given back and two hours of overtime more: the day in the salary, the hours by hand.
    #[test]
    fn overtime_that_was_paid_by_hand_is_settled_by_hand() {
        let priced = |overtime_by_hand, before: i64, after: i64| {
            let taken = |absent, hours: i64| Taken {
                absent,
                overtime: hours * 60,
                ..Taken::default()
            };
            let priced = Priced {
                policy: policy(SheetDeductionRule::MinuteRate),
                rates: AttendanceRates {
                    overtime_by_hand,
                    ..RATES
                },
                price: DayPrice::default(),
                before: taken(1, before),
                after: taken(0, after),
                typed: (false, false),
            };
            (priced.amount(), priced.by_hand())
        };
        assert_eq!(priced(false, 0, 2), (20_000 + 7_083, 0));
        assert_eq!(priced(true, 0, 2), (20_000, 7_083));
        assert_eq!(priced(true, 2, 0), (20_000, -7_083));
        let difference = |by_hand| PaidDifference {
            month: "2026-11".to_owned(),
            sheet_id: Uuid::nil(),
            amount: 20_000,
            by_hand,
            difference_ids: Vec::new(),
            consent_on: None,
        };
        let shown = outside_run(&[difference(0), difference(-7_083)]);
        assert_eq!(shown.len(), 1);
        assert_eq!(
            (shown[0].code.as_str(), shown[0].amount),
            ("ATTENDANCE_DIFFERENCE_2026_11", -7_083)
        );
    }

    /// 1000 ÷ (HOURS − 2): it works for every month but one of two hours, and a difference to or from that one is not known.
    #[test]
    fn a_whole_formula_of_overtime_prices_the_hours_before_and_after() {
        use crate::formula::{Exact, Operator, Part, Sentence, Variable};
        use crate::item_base::{ItemBase, OwnFormula};
        use crate::item_rules::LineFormula;
        let op = |name| Part::Operator { name };
        let number = |value: &str| Part::Number {
            value: value.to_owned(),
        };
        let parts = vec![
            number("1000"),
            op(Operator::DividedBy),
            Part::Open,
            Part::Variable {
                key: Variable::Hours.key().to_owned(),
            },
            op(Operator::Minus),
            number("2"),
            Part::Close,
        ];
        let base = ItemBase {
            monthly: Exact::ZERO,
            rule: LineFormula {
                sentence: Sentence {
                    ar: String::new(),
                    en: String::new(),
                },
                values: Vec::new(),
                raised_to: None,
                lowered_to: None,
            },
            problem: None,
            fixed: None,
            own: Some(OwnFormula {
                parts,
                items: BTreeMap::from([("PHONE".to_owned(), Exact::new(1, 3).unwrap())]),
            }),
        };
        let rates = AttendanceRates {
            bases: BTreeMap::from([(OVERTIME.to_owned(), base)]),
            ..RATES
        };
        let kept: AttendanceRates =
            serde_json::from_value(serde_json::to_value(&rates).unwrap()).unwrap();
        assert_eq!(rates, kept);
        let hours = |hours: i64| Taken {
            overtime: hours * 60,
            ..Taken::default()
        };
        let policy = policy(SheetDeductionRule::MinuteRate);
        // 1000 for 3 hours, 500 for 4; the floor is 35.42 an hour.
        assert_eq!(
            hours(4).pay(&policy, &kept, DayPrice::default())
                - hours(3).pay(&policy, &kept, DayPrice::default()),
            -50_000
        );
        assert!(!moves_an_unknown_base(
            &policy,
            &kept,
            DayPrice::default(),
            &hours(3),
            &hours(4)
        ));
        assert!(moves_an_unknown_base(
            &policy,
            &kept,
            DayPrice::default(),
            &hours(2),
            &hours(3)
        ));
        assert!(moves_an_unknown_base(
            &policy,
            &kept,
            DayPrice::default(),
            &hours(3),
            &hours(2)
        ));
        // No overtime: nothing to work out.
        assert!(!moves_an_unknown_base(
            &policy,
            &kept,
            DayPrice::default(),
            &hours(0),
            &hours(3)
        ));
    }

    #[test]
    fn a_difference_is_the_gap_of_two_calculations() {
        let absent = day(DayStatus::Absent);
        let present = day(DayStatus::Present);
        let mut excused = absent.clone();
        excused.absence_excused = true;
        let gap = |before: &SheetDayValue, after: &SheetDayValue| {
            pay(std::slice::from_ref(after)) - pay(std::slice::from_ref(before))
        };
        assert_eq!(gap(&absent, &present), 20_000);
        assert_eq!(gap(&present, &absent), -20_000);
        assert_eq!(gap(&excused, &present), 0);
        let mut overtime = present.clone();
        overtime.overtime_accepted_minutes = 120;
        // 2 hours at 25.00 + half of 20.83.
        assert_eq!(gap(&present, &overtime), 7_083);
        // An absence that turned out to be an unpaid leave costs the same day.
        let mut leave = day(DayStatus::OnLeave);
        leave.leave_type_code = Some("unpaid".to_owned());
        assert_eq!(gap(&absent, &leave), 0);
        assert_eq!(gap(&present, &leave), -20_000);
        leave.leave_type_code = Some("annual".to_owned());
        assert_eq!(gap(&absent, &leave), 20_000);
    }

    #[test]
    fn the_allowance_of_the_month_counts_once() {
        // 30 late minutes a month are free. 20 + 20 cost 10; without the second day nothing.
        let mut late = day(DayStatus::Present);
        late.late_minutes = 20;
        let punctual = day(DayStatus::Present);
        let before = pay(&[late.clone(), late.clone()]);
        let after = pay(&[late, punctual]);
        // 10 minutes at 25.00 an hour.
        assert_eq!(after - before, 417);
    }

    #[test]
    fn a_line_is_named_after_its_month() {
        let code = line_code("2026-11");
        assert!(crate::is_code(&code));
        assert!(is_line_code(&code));
        let mut lines = [
            line(&code, LineKind::Earning, 100),
            line("BONUS", LineKind::Earning, 100),
        ];
        name_lines(&mut lines);
        assert_eq!(lines[0].name_ar.as_deref(), Some("فرق حضور نوفمبر 2026"));
        assert_eq!(
            lines[0].name_en.as_deref(),
            Some("Attendance difference, November 2026")
        );
        assert_eq!(lines[1].name_ar, None);
    }
}
