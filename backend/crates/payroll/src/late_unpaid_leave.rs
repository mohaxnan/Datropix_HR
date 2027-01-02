//! Leave without pay that no salary took, because it was approved after the run of its month was locked, and the other way round: leave that
//! a locked salary took and that was taken back since (T-0294). A changed day of a confirmed sheet becomes a difference; this list is for the
//! days nobody judges: of a month paid without a confirmed sheet, of a sheet HR left out as a whole or that left him out, and days after an
//! early closing day from before T-0293.
//!
//! - **What was taken** is the leave in force when the run was locked, or at the last standing correction that changed the days of it
//!   ([`attendance::sheet::LeaveTaken`]). So a month that was corrected is off the list, and nothing counts twice.
//! - **What is right** is the leave that is approved today, on the days the payslip counted.
//! - **Paid leave** that changed after the lock is here too ([`LateUnpaidLeave::paid_days`], q1176-2). The salary took nothing for it, but it
//!   may have taken the day as an absence that is leave now, or paid a day as leave on which he was absent. Only live attendance knows, and
//!   then the amount is that of a correction; a payslip that is right is not listed. In every other month the amount is null and HR looks at
//!   the payslip: for a day that is no leave any more, for sick leave, and for a day that is leave now when the payslip has a deduction that
//!   can be for days ([`FOR_DAYS`]). A correction that changed such a deduction is HR's answer.
//! - **A day with a difference** is not here, whatever HR answered: the difference settles it. A month whose sheet is open, although its run
//!   was sent without it, is not here either: the sheet will judge those days.
//! - **The amount** is what a correction would move, never more than the month paid. In a month paid from live attendance a day without a
//!   punch was an absence already, so the leave moves nothing there: the calculation of the correction says it
//!   ([`crate::corrections::days_off_moved`]). Every other month took nothing for such a day, and the amount is the daily wage of the
//!   payslip times the days.
//! - **Nothing is taken by itself.** HR corrects the payslip ([`crate::corrections`]), or leaves the row with a reason ([`leave`], migration
//!   0178). That holds for exactly these days and this amount: when one of them moves, the row is open again. It can be taken back.
//! - Nobody leaves his own row, except the account owner.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use attendance::sheet::{SheetOf, days_judged, days_with_difference, is_owner};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{
    AppError, CivilDate, EmployeeRef, ErrorCode, Money, PageInfo, PageRequest, Timestamp,
};
use leave::payroll::{PaidLeave, UnpaidLeave};
use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::types::Json;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::attendance_month::{AttendanceRates, RaisedRates};
use crate::calc::{
    DayBasis, DayPrice, EARLY_LEAVE, LineKind, LineUnit, PayLine, SHORT_HOURS, SICK_LEAVE_REDUCED,
    WORK_DAYS_ADDED, WORK_DAYS_DEDUCTED, counted, mul_div,
};
use crate::corrections::{PayslipCorrectionWaitsFor, days_off_moved, month_text, waits_for};
use crate::entry_names::PENALTY_BY_HAND;
use crate::item_base::{ABSENCE, ItemBase, LATE, MISSING_PUNCH, UNPAID_LEAVE, days_at_their_base};
use crate::open_differences::month_filter;
use crate::open_payments::{matches, needle};
use crate::payslips::PayslipFacts;
use crate::runs::{OTHER_DEDUCTION, lock_status};
use crate::sick_review::days_counted;
use crate::unconfirmed::leave_taken_in;
use crate::work_days::Employment;
use crate::{Payroll, RUN_MANAGE, RUN_READ, conflict, field_error, invalid, query_failed};

pub const LATE_LEAVE_LEFT: Action = Action::new("payroll.late_unpaid_leave.leave");
pub const LATE_LEAVE_TAKEN_BACK: Action = Action::new("payroll.late_unpaid_leave.take_back");

const REASON: std::ops::RangeInclusive<usize> = 10..=300;
const DAY_X100: i64 = 100;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LateUnpaidLeaveState {
    /// Nobody decided: correct the payslip, or leave it with a reason.
    #[default]
    Open,
    /// HR left it as it was paid (`left`).
    Left,
}

/// A day that was paid another way than is right today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LateUnpaidLeaveDay {
    pub date: CivilDate,
    /// What the salary took of the day for unpaid leave, in hundredths: 0, 50 or 100.
    pub taken_x100: i64,
    /// What is right today.
    pub right_x100: i64,
}

/// A day of a paid leave that changed after the month was locked. 0 then and 100 now: it is leave now, and he may be owed what the salary
/// took of it. 100 then and 0 now: it is no leave any more, and he may have been paid too much. The same on both sides: another kind of
/// leave, one of them sick leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LatePaidLeaveDay {
    pub date: CivilDate,
    /// Paid leave of the day when the month was locked, in hundredths: 0, 50 or 100.
    pub then_x100: i64,
    /// Paid leave of the day today.
    pub now_x100: i64,
}

/// Why HR left a row, who and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LateUnpaidLeaveLeft {
    pub reason: String,
    /// Null when he is no employee.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    pub at: Timestamp,
}

/// A locked payslip that took another unpaid leave than is right today, or whose paid leave changed after the lock, on days no attendance
/// sheet settles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LateUnpaidLeave {
    /// Correct it at `/v1/payroll/runs/{run_id}/payslips/{employee.id}/corrections`.
    pub run_id: Uuid,
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`, of the run.
    pub month: String,
    pub employee: EmployeeRef,
    pub state: LateUnpaidLeaveState,
    /// Only the days of unpaid leave that differ, oldest first. Empty for a row about paid leave alone.
    pub days: Vec<LateUnpaidLeaveDay>,
    /// The days of paid leave that changed after the lock, oldest first; none of them is in `days`. Always sent.
    pub paid_days: Vec<LatePaidLeaveDay>,
    /// The sum of `taken_x100` of `days`, in hundredths of a day.
    pub taken_days_x100: i64,
    /// The sum of `right_x100` of `days`.
    pub right_days_x100: i64,
    /// What a correction would move: below zero = to be taken from him, above zero = he gets it. 0: nothing. In a month paid from live
    /// attendance the salary took the day as an absence already, or it stays one without the leave; the correction only gives it its right
    /// name. Null when it cannot be worked out, always with `paid_days` in a month that was not paid from live attendance: HR checks the
    /// payslip by hand. The preview of the correction has the figures that count.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// Who pays or takes it once the payslip is corrected.
    pub waits_for: PayslipCorrectionWaitsFor,
    /// The caller's own row, and he is not the account owner: somebody else leaves it or takes that back.
    pub own_record: bool,
    /// The mark of these days and this amount, to send back as `check`.
    pub check: String,
    /// Only with LEFT, else null.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left: Option<LateUnpaidLeaveLeft>,
}

/// How many payslips are open, and their amounts on both sides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LateUnpaidLeaveSum {
    pub count: i64,
    /// In favour of employees, 0 or above.
    pub to_pay: Money,
    /// Against employees, 0 or below.
    pub to_take: Money,
    /// Payslips without an amount: they are in no sum.
    pub without_amount: i64,
    /// Payslips whose amount is 0: nothing is owed on either side.
    pub without_effect: i64,
}

impl LateUnpaidLeaveSum {
    fn of(amounts: impl IntoIterator<Item = Option<i64>>) -> Self {
        let (mut count, mut to_pay, mut to_take) = (0, 0, 0);
        let (mut without_amount, mut without_effect) = (0, 0);
        for amount in amounts {
            count += 1;
            match amount {
                Some(amount) => {
                    to_pay += amount.max(0);
                    to_take += amount.min(0);
                    without_effect += i64::from(amount == 0);
                }
                None => without_amount += 1,
            }
        }
        LateUnpaidLeaveSum {
            count,
            to_pay: Money::from_halalas(to_pay),
            to_take: Money::from_halalas(to_take),
            without_amount,
            without_effect,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LateUnpaidLeavePage {
    /// Of everything that matches the filter, on every page.
    pub sum: LateUnpaidLeaveSum,
    /// The oldest month first, then by employee code.
    pub items: Vec<LateUnpaidLeave>,
    pub page: PageInfo,
}

#[derive(Debug, Clone, Default)]
pub struct LateUnpaidLeaveFilter {
    /// OPEN when it is left out.
    pub state: Option<LateUnpaidLeaveState>,
    pub legal_entity_id: Option<Uuid>,
    /// `YYYY-MM`.
    pub month: Option<String>,
    pub employee_id: Option<Uuid>,
    /// A part of the name or of the employee number.
    pub q: Option<String>,
}

/// Leaves a row as it was paid. 400 `reason` LENGTH.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LateUnpaidLeaveInput {
    /// 10 to 300 characters. Kept with who and when.
    #[cfg_attr(feature = "openapi", schema(min_length = 10, max_length = 300))]
    pub reason: String,
    /// `check` of the row that was read.
    #[cfg_attr(feature = "openapi", schema(max_length = 64))]
    pub check: String,
}

/// What is asked for.
#[derive(Debug, Clone, Copy, Default)]
struct Scope {
    employee: Option<Uuid>,
    entity: Option<Uuid>,
    /// Only months that begin before this day.
    before: Option<NaiveDate>,
}

/// One payslip that took another leave than is right.
#[derive(Debug, Clone)]
struct Found {
    run_id: Uuid,
    entity: Uuid,
    month: NaiveDate,
    employee: Uuid,
    days: Vec<LateUnpaidLeaveDay>,
    paid_days: Vec<LatePaidLeaveDay>,
    amount: Option<i64>,
    check: String,
    left: Option<(String, Uuid, DateTime<Utc>)>,
}

/// (run, employee, legal entity, month start and end, facts, day basis of the run, what a later correction priced the month from, what HR
/// left: mark, reason, who, when, gross pay, a deduction that can be for days is or was on it, the last correction that changed one)
type Row = (
    Uuid,
    Uuid,
    Uuid,
    NaiveDate,
    NaiveDate,
    Json<PayslipFacts>,
    String,
    Option<Json<RaisedRates>>,
    Option<String>,
    Option<String>,
    Option<Uuid>,
    Option<DateTime<Utc>>,
    i64,
    bool,
    Option<DateTime<Utc>>,
);

/// The lines with which days or hours are taken off, by the calculation or by hand.
const FOR_DAYS: [&str; 12] = [
    ABSENCE,
    MISSING_PUNCH,
    UNPAID_LEAVE,
    SICK_LEAVE_REDUCED,
    LATE,
    EARLY_LEAVE,
    SHORT_HOURS,
    WORK_DAYS_DEDUCTED,
    WORK_DAYS_ADDED,
    OTHER_DEDUCTION,
    PENALTY_BY_HAND,
    "DED_READY_ADJUSTMENT",
];

/// The lines of `$lines` that are for days: one of `$8`, or a deduction under a name that HR typed.
macro_rules! for_days {
    ($lines:literal) => {
        concat!(
            "FROM jsonb_array_elements(",
            $lines,
            ") AS line WHERE line->>'code' = ANY($8) OR (line->>'kind' = 'DEDUCTION' AND line->>'name_ar' IS NOT NULL)"
        )
    };
}

/// The locked payslips of those whose leave changed after the lock. The window of a run can begin in the month before its own.
async fn payslips_of_changed(
    tx: &mut TenantTx,
    leaves: &[&UnpaidLeave],
    scope: Scope,
) -> Result<Vec<Row>, AppError> {
    let people: Vec<Uuid> = leaves.iter().map(|leave| leave.employee_id).collect();
    let starts: Vec<NaiveDate> = leaves.iter().map(|leave| leave.start).collect();
    let ends: Vec<NaiveDate> = leaves.iter().map(|leave| leave.end).collect();
    let changed: Vec<DateTime<Utc>> = leaves.iter().map(|leave| leave.changed_at()).collect();
    sqlx::query_as(concat!(
        "SELECT p.run_id, p.employee_id, r.legal_entity_id, r.period_start, r.period_end, p.facts, r.day_basis, raised.attendance_rates, \
                l.facts_digest, l.reason, l.left_by_membership_id, l.left_at, p.gross_amount, \
                EXISTS (SELECT 1 ", for_days!("p.lines"), ") OR COALESCE(corrected.for_days, false), corrected.changed_at \
         FROM payroll_runs r JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         LEFT JOIN LATERAL (SELECT k.attendance_rates FROM payroll_payslip_corrections k \
             WHERE k.tenant_id = p.tenant_id AND k.run_id = p.run_id AND k.employee_id = p.employee_id \
               AND k.attendance_rates IS NOT NULL AND k.cancel_reason IS DISTINCT FROM 'MISTAKE' \
             ORDER BY k.seq DESC LIMIT 1) raised ON true \
         LEFT JOIN LATERAL (SELECT bool_or(one.fixed IS NOT NULL) AS for_days, \
                                   max(one.created_at) FILTER (WHERE one.wrong IS DISTINCT FROM one.fixed) AS changed_at \
             FROM (SELECT k.created_at, \
                     (SELECT string_agg(concat_ws('/', line->>'code', line->>'name_ar', line->>'amount'), ',' ORDER BY line->>'code', \
                        line->>'name_ar', line->>'amount') ", for_days!("k.wrong_lines"), ") AS wrong, \
                     (SELECT string_agg(concat_ws('/', line->>'code', line->>'name_ar', line->>'amount'), ',' ORDER BY line->>'code', \
                        line->>'name_ar', line->>'amount') ", for_days!("k.right_lines"), ") AS fixed \
                   FROM payroll_payslip_corrections k \
                   WHERE k.tenant_id = p.tenant_id AND k.run_id = p.run_id AND k.employee_id = p.employee_id \
                     AND k.cancel_reason IS DISTINCT FROM 'MISTAKE') one) corrected ON true \
         LEFT JOIN payroll_late_leave_left l ON l.tenant_id = p.tenant_id AND l.run_id = p.run_id AND l.employee_id = p.employee_id \
           AND l.ended_at IS NULL \
         WHERE r.tenant_id = $1 AND r.status = 'LOCKED' AND NOT r.is_trial \
           AND ($6::uuid IS NULL OR r.legal_entity_id = $6) AND ($7::date IS NULL OR r.period_start < $7) \
           AND EXISTS (SELECT 1 FROM UNNEST($2::uuid[], $3::date[], $4::date[], $5::timestamptz[]) AS c (employee_id, first, last, changed) \
                       WHERE c.employee_id = p.employee_id AND c.changed > r.locked_at AND c.first <= r.period_end \
                         AND c.last >= r.period_start - interval '2 months') \
         ORDER BY r.period_start, p.employee_code, r.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(people)
    .bind(starts)
    .bind(ends)
    .bind(changed)
    .bind(scope.entity)
    .bind(scope.before)
    .bind(&FOR_DAYS[..])
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read locked payslips with a later leave"))
}

/// (first day, last day, lock) of the locked runs, as [`payslips_of_changed`] reads them.
async fn locked_runs(
    tx: &mut TenantTx,
    scope: Scope,
) -> Result<Vec<(NaiveDate, NaiveDate, DateTime<Utc>)>, AppError> {
    sqlx::query_as(
        "SELECT (r.period_start - interval '2 months')::date, r.period_end, min(r.locked_at) FROM payroll_runs r \
         WHERE r.tenant_id = $1 AND r.status = 'LOCKED' AND r.locked_at IS NOT NULL AND NOT r.is_trial \
           AND ($2::uuid IS NULL OR r.legal_entity_id = $2) AND ($3::date IS NULL OR r.period_start < $3) \
         GROUP BY r.period_start, r.period_end",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(scope.entity)
    .bind(scope.before)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the locked runs"))
}

/// The days of `first..=last` on which the leave that counts today is not the one that counted at `taken_at`.
fn changed_days(
    leaves: &[UnpaidLeave],
    (first, last): (NaiveDate, NaiveDate),
    taken_at: DateTime<Utc>,
) -> Vec<LateUnpaidLeaveDay> {
    let mut days: BTreeMap<NaiveDate, (i64, i64)> = BTreeMap::new();
    for leave in leaves {
        let (then, now) = (leave.in_force(taken_at), leave.approved);
        if then == now {
            continue;
        }
        let (from, to) = (leave.start.max(first), leave.end.min(last));
        for date in from.iter_days().take_while(|date| *date <= to) {
            days.entry(date).or_default();
        }
    }
    for (date, (taken, right)) in &mut days {
        for leave in leaves
            .iter()
            .filter(|leave| (leave.start..=leave.end).contains(date))
        {
            *taken += i64::from(leave.in_force(taken_at)) * leave.day_x100;
            *right += i64::from(leave.approved) * leave.day_x100;
        }
        (*taken, *right) = ((*taken).min(DAY_X100), (*right).min(DAY_X100));
    }
    days.into_iter()
        .filter(|(_, (taken, right))| taken != right)
        .map(|(date, (taken_x100, right_x100))| LateUnpaidLeaveDay {
            date: CivilDate::from_naive(date),
            taken_x100,
            right_x100,
        })
        .collect()
}

/// The days of paid leave that changed since `taken_at`, and whether sick leave is part of the change. A day on the list of unpaid leave is not
/// here too. `took_days`: the payslip has a deduction that can be for days; without one a day that became leave was paid in full and stays so.
fn changed_paid_days(
    leaves: &[PaidLeave],
    span: (NaiveDate, NaiveDate),
    taken_at: DateTime<Utc>,
    unpaid: &[LateUnpaidLeaveDay],
    took_days: bool,
) -> Vec<LatePaidLeaveDay> {
    let mut days: BTreeMap<CivilDate, (i64, i64, bool)> = BTreeMap::new();
    // Apart, so that a day of annual leave that became sick leave is a change.
    for tiered in [false, true] {
        let some: Vec<UnpaidLeave> = leaves
            .iter()
            .filter(|one| one.tiered == tiered)
            .map(|one| one.leave.clone())
            .collect();
        for one in changed_days(&some, span, taken_at) {
            let day = days.entry(one.date).or_default();
            day.0 += one.taken_x100;
            day.1 += one.right_x100;
            day.2 |= tiered;
        }
    }
    days.into_iter()
        .filter(|(date, (then, now, tiered))| {
            (*tiered || then > now || took_days) && unpaid.iter().all(|one| one.date != *date)
        })
        .map(|(date, (then, now, _))| LatePaidLeaveDay {
            date,
            then_x100: then.min(DAY_X100),
            now_x100: now.min(DAY_X100),
        })
        .collect()
}

/// What `days_x100` of unpaid leave cost at the monthly `wage` ([`crate::calc::EmployeeMonth`] prices them so); None when the base of them
/// could not be worked out for him.
fn cost(days_x100: i64, wage: i64, base: Option<&ItemBase>, price: DayPrice) -> Option<i64> {
    if base.is_some_and(|base| base.problem.is_some()) {
        return None;
    }
    let size = days_x100.abs();
    let amount = mul_div(
        i128::from(wage),
        i128::from(size),
        i128::from(price.taken_off()) * i128::from(DAY_X100),
    );
    let line = PayLine {
        quantity_x100: (size % DAY_X100 != 0).then_some(size),
        ..counted(
            UNPAID_LEAVE,
            LineKind::Deduction,
            amount,
            size / DAY_X100,
            LineUnit::Days,
        )
    };
    let line = match base {
        Some(base) => days_at_their_base(line, base, price),
        None => line,
    };
    Some(line.amount * days_x100.signum())
}

/// What a correction would move: below zero = taken. A day of the month before has the pay of its own (T-0288).
fn worth(
    days: &[LateUnpaidLeaveDay],
    rates: Option<&AttendanceRates>,
    employment: Option<&Employment>,
    price: DayPrice,
) -> Option<i64> {
    let more = |one: &LateUnpaidLeaveDay| one.taken_x100 - one.right_x100;
    let Some(rates) = rates else {
        let wage = employment?.wage_of_days();
        return cost(days.iter().map(more).sum(), wage, None, price);
    };
    let of_before = |date: CivilDate| {
        let mut before = rates.before_month.iter();
        before.position(|one| one.has(date.as_naive()))
    };
    let mut parts: BTreeMap<Option<usize>, i64> = BTreeMap::new();
    for one in days {
        *parts.entry(of_before(one.date)).or_default() += more(one);
    }
    parts
        .into_iter()
        .map(|(part, days_x100)| match part {
            Some(index) => {
                let pay = &rates.before_month[index];
                cost(days_x100, pay.days_wage, pay.bases.get(UNPAID_LEAVE), price)
            }
            None => {
                let wage = rates.days_wage.unwrap_or(rates.monthly_wage);
                cost(days_x100, wage, rates.bases.get(UNPAID_LEAVE), price)
            }
        })
        .sum()
}

/// What the month paid for its days: no number of them costs more (31 days at a thirtieth each would).
fn most(rates: Option<&AttendanceRates>, employment: Option<&Employment>, gross: i64) -> i64 {
    let wage = match rates {
        Some(rates) => Some(rates.fixed_pay.unwrap_or(rates.monthly_wage)),
        None => employment.map(Employment::wage_of_days),
    };
    wage.unwrap_or(gross).min(gross).max(0)
}

fn mark(
    days: &[LateUnpaidLeaveDay],
    paid_days: &[LatePaidLeaveDay],
    amount: Option<i64>,
) -> Result<String, AppError> {
    // Without paid leave the mark is the one that rows were left with before.
    let text = if paid_days.is_empty() {
        serde_json::to_vec(&(days, amount))
    } else {
        serde_json::to_vec(&(days, paid_days, amount))
    }
    .map_err(|_| AppError::internal())?;
    let hash = digest::digest(&digest::SHA256, &text);
    Ok(hash
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

async fn find(module: &Payroll, tx: &mut TenantTx, scope: Scope) -> Result<Vec<Found>, AppError> {
    let locked = locked_runs(tx, scope).await?;
    if locked.is_empty() {
        return Ok(Vec::new());
    }
    let leaves = leave::payroll::unpaid_leaves(tx, scope.employee).await?;
    let paid = leave::payroll::paid_leaves_changed(tx, scope.employee, &locked).await?;
    if leaves.is_empty() && paid.is_empty() {
        return Ok(Vec::new());
    }
    let all: Vec<&UnpaidLeave> = leaves
        .iter()
        .chain(paid.iter().map(|one| &one.leave))
        .collect();
    let rows = payslips_of_changed(tx, &all, scope).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut of_person: HashMap<Uuid, Vec<UnpaidLeave>> = HashMap::new();
    for leave in leaves {
        of_person.entry(leave.employee_id).or_default().push(leave);
    }
    let mut paid_of_person: HashMap<Uuid, Vec<PaidLeave>> = HashMap::new();
    for one in paid {
        let his = paid_of_person.entry(one.leave.employee_id).or_default();
        his.push(one);
    }

    // When each payslip, or its last correction, took the leave.
    let mut in_run: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for row in &rows {
        in_run.entry(row.0).or_default().push(row.1);
    }
    // The last time it took unpaid leave, and the lock.
    let mut taken_at: HashMap<(Uuid, Uuid), (DateTime<Utc>, DateTime<Utc>)> = HashMap::new();
    for (run, people) in &in_run {
        for (employee, taken) in leave_taken_in(tx, *run, people).await? {
            if let Some(moments) = taken.last(None).zip(taken.locked_at()) {
                taken_at.insert((*run, employee), moments);
            }
        }
    }

    let mut changed: Vec<Changed> = Vec::new();
    for row in rows {
        let Some((at, locked)) = taken_at.get(&(row.0, row.1)) else {
            continue;
        };
        let leaves = of_person.get(&row.1).map_or(&[][..], Vec::as_slice);
        let span = days_counted(&row.5.0, (row.3, row.4));
        let days = changed_days(leaves, span, *at);
        // A correction of a month paid from live attendance is calculated again, so the amount says whether it settled the day. In any
        // other month HR typed it.
        let since = match row.14 {
            Some(corrected) if !paid_live(&row.5.0) => corrected.max(*locked),
            _ => *locked,
        };
        let paid = paid_of_person.get(&row.1).map_or(&[][..], Vec::as_slice);
        let paid_days = changed_paid_days(paid, span, since, &days, row.13);
        if !(days.is_empty() && paid_days.is_empty()) {
            changed.push(Changed {
                row,
                days,
                paid_days,
            });
        }
    }
    let settled = settled_days(tx, &changed).await?;

    let mut found = Vec::with_capacity(changed.len());
    for one in changed {
        let Changed {
            row:
                (
                    run_id,
                    employee,
                    entity,
                    month,
                    last,
                    facts,
                    day_basis,
                    raised,
                    kept,
                    reason,
                    by,
                    left,
                    gross,
                    ..,
                ),
            mut days,
            mut paid_days,
        } = one;
        let Some(judged) = settled.judged(&facts.0, month) else {
            continue;
        };
        let open = |date: CivilDate| {
            let day = (employee, date.as_naive());
            !settled.differences.contains(&day) && !judged.iter().any(|days| days.contains(&day))
        };
        days.retain(|one| open(one.date));
        paid_days.retain(|one| open(one.date));
        if days.is_empty() && paid_days.is_empty() {
            continue;
        }
        let live = paid_live(&facts.0);
        let price = DayPrice {
            day_basis: DayBasis::from_db(&day_basis).ok_or_else(AppError::internal)?,
            days_in_month: (last - month).num_days() + 1,
        };
        let PayslipFacts {
            attendance,
            employment,
            ..
        } = facts.0;
        let rates = attendance.and_then(|used| used.rates);
        let rates = rates.map(|rates| match &raised {
            Some(raised) => rates.at(raised),
            None => rates,
        });
        let amount = if live {
            // Boxed: it is the reading half of a calculation.
            Box::pin(days_off_moved(module, tx, run_id, employee)).await?
        } else if !paid_days.is_empty() {
            // Nobody recorded whether he worked: HR looks at the payslip.
            None
        } else {
            let paid = most(rates.as_ref(), employment.as_ref(), gross);
            worth(&days, rates.as_ref(), employment.as_ref(), price)
                .map(|amount| amount.clamp(-paid, paid))
        };
        if days.is_empty() && amount == Some(0) {
            // The salary is right: it took nothing for these days, and nothing is missing.
            continue;
        }
        let check = mark(&days, &paid_days, amount)?;
        let left = kept
            .filter(|kept| *kept == check)
            .and(reason)
            .zip(by)
            .zip(left)
            .map(|((reason, by), at)| (reason, by, at));
        found.push(Found {
            run_id,
            entity,
            month,
            employee,
            days,
            paid_days,
            amount,
            check,
            left,
        });
    }
    Ok(found)
}

/// A locked payslip with the days that changed.
struct Changed {
    row: Row,
    days: Vec<LateUnpaidLeaveDay>,
    paid_days: Vec<LatePaidLeaveDay>,
}

fn paid_live(facts: &PayslipFacts) -> bool {
    let used = facts.attendance.as_ref();
    used.is_some_and(|used| used.source == SheetAttendanceSource::Live)
}

/// Employee and day.
type Days = HashSet<(Uuid, NaiveDate)>;

/// The days that attendance settles, of some payslips.
#[derive(Debug, Default)]
struct Settled {
    differences: Days,
    /// None = that sheet is not in force.
    sheets: BTreeMap<(SheetOf, NaiveDate), Option<Days>>,
}

impl Settled {
    /// What the sheets of a payslip judged; None while one of them is open.
    fn judged(&self, facts: &PayslipFacts, month: NaiveDate) -> Option<Vec<&Days>> {
        sheets_of(facts)
            .map(|of| self.sheets.get(&(of, month)).and_then(Option::as_ref))
            .collect()
    }
}

/// The sheets a payslip was calculated from.
fn sheets_of(facts: &PayslipFacts) -> impl Iterator<Item = SheetOf> + '_ {
    let used = facts.attendance.as_ref();
    used.filter(|used| used.source == SheetAttendanceSource::ConfirmedSheet)
        .into_iter()
        .flat_map(|used| &used.sheets)
        .map(|sheet| SheetOf {
            entity: sheet.legal_entity_id,
            group: sheet.pay_group_id,
        })
}

async fn settled_days(tx: &mut TenantTx, changed: &[Changed]) -> Result<Settled, AppError> {
    let people: BTreeSet<Uuid> = changed.iter().map(|one| one.row.1).collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let mut settled = Settled {
        differences: days_with_difference(tx, &people).await?,
        sheets: BTreeMap::new(),
    };
    let mut wanted: BTreeMap<(SheetOf, NaiveDate), Vec<Uuid>> = BTreeMap::new();
    for Changed { row, .. } in changed {
        for of in sheets_of(&row.5.0) {
            wanted.entry((of, row.3)).or_default().push(row.1);
        }
    }
    for ((of, month), people) in wanted {
        let days = days_judged(tx, of, month, &people).await?;
        settled.sheets.insert((of, month), days);
    }
    Ok(settled)
}

async fn shown(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    found: Vec<Found>,
) -> Result<Vec<LateUnpaidLeave>, AppError> {
    let people: BTreeSet<Uuid> = found.iter().map(|one| one.employee).collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let refs: Vec<Uuid> = people
        .iter()
        .copied()
        .chain(found.iter().filter_map(|one| Some(one.left.as_ref()?.1)))
        .collect();
    let org = module.attendance.approvals.org.clone();
    let names = org.names(tx, &refs).await?;
    let waits = waits_for(tx, &people).await?;
    let own = own_record(tx, caller, &people).await?;
    found
        .into_iter()
        .map(|one| {
            let sum = |of: fn(&LateUnpaidLeaveDay) -> i64| one.days.iter().map(of).sum();
            let employee = names.get(&one.employee).cloned();
            Ok(LateUnpaidLeave {
                run_id: one.run_id,
                legal_entity_id: one.entity,
                month: month_text(one.month),
                employee: employee.ok_or_else(AppError::internal)?,
                state: match one.left {
                    Some(_) => LateUnpaidLeaveState::Left,
                    None => LateUnpaidLeaveState::Open,
                },
                taken_days_x100: sum(|day| day.taken_x100),
                right_days_x100: sum(|day| day.right_x100),
                days: one.days,
                paid_days: one.paid_days,
                amount: one.amount.map(Money::from_halalas),
                waits_for: waits
                    .get(&one.employee)
                    .copied()
                    .unwrap_or(PayslipCorrectionWaitsFor::NextRun),
                own_record: own == Some(one.employee),
                check: one.check,
                left: one.left.map(|(reason, by, at)| LateUnpaidLeaveLeft {
                    reason,
                    by: names.get(&by).cloned(),
                    at: Timestamp::from_datetime(at),
                }),
            })
        })
        .collect()
}

/// The caller himself when he is one of `people` and may not decide about himself.
async fn own_record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    people: &[Uuid],
) -> Result<Option<Uuid>, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    match own.filter(|own| people.contains(own)) {
        Some(own) if !is_owner(tx, caller).await? => Ok(Some(own)),
        _ => Ok(None),
    }
}

/// Needs `payroll.run.read`. The locked payslips of the company that took another unpaid leave than is right today, on days no attendance
/// sheet settles; also of people who left. Reads only.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    filter: &LateUnpaidLeaveFilter,
    page: &PageRequest,
) -> Result<LateUnpaidLeavePage, AppError> {
    let month = month_filter("month", filter.month.as_deref())?.map(month_text);
    let needle = needle(filter.q.as_deref())?;
    let after = page.cursor.as_deref().map(parse_cursor).transpose()?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let scope = Scope {
        employee: filter.employee_id,
        entity: filter.legal_entity_id,
        before: None,
    };
    let found = find(module, &mut tx, scope).await?;
    let mut items = shown(module, &mut tx, caller, found).await?;
    let after = match after {
        Some((month, run, employee)) => {
            let org = module.attendance.approvals.org.clone();
            let mut him = org.names(&mut tx, &[employee]).await?;
            let him = him
                .remove(&employee)
                .ok_or_else(|| invalid("cursor", "INVALID"))?;
            Some((month, him.employee_code, run))
        }
        None => None,
    };
    tx.commit().await?;

    let state = filter.state.unwrap_or_default();
    items.retain(|item| {
        let him = &item.employee;
        item.state == state
            && month.as_ref().is_none_or(|month| item.month == *month)
            && matches(
                needle.as_deref(),
                [&him.employee_code, &him.full_name_ar, &him.full_name_en],
            )
    });
    let sum = LateUnpaidLeaveSum::of(items.iter().map(|item| item.amount.map(|a| a.halalas())));
    let key = |item: &LateUnpaidLeave| {
        (
            item.month.clone(),
            item.employee.employee_code.clone(),
            item.run_id,
        )
    };
    items.sort_by_cached_key(key);
    if let Some(after) = after {
        items.retain(|item| key(item) > after);
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = items.len() > limit;
    items.truncate(limit);
    let page = match (more, items.last()) {
        (true, Some(last)) => PageInfo::more(format!(
            "{}_{}_{}",
            last.month, last.run_id, last.employee.id
        ))
        .map_err(|_| AppError::internal())?,
        _ => PageInfo::last(),
    };
    Ok(LateUnpaidLeavePage { sum, items, page })
}

/// (month, run, employee) of the last row of a page.
fn parse_cursor(cursor: &str) -> Result<(String, Uuid, Uuid), AppError> {
    let mut parts = cursor.split('_');
    let id = |part: Option<&str>| part.and_then(|part| Uuid::parse_str(part).ok());
    let month = parts.next().map(str::to_owned);
    match (month, id(parts.next()), id(parts.next()), parts.next()) {
        (Some(month), Some(run), Some(employee), None) => Ok((month, run, employee)),
        _ => Err(invalid("cursor", "INVALID")),
    }
}

/// What the check of `(legal entity, month)` names before its run: the open rows of earlier months.
pub(crate) async fn before_run(
    module: &Payroll,
    tx: &mut TenantTx,
    (entity, month): (Uuid, NaiveDate),
) -> Result<LateUnpaidLeaveSum, AppError> {
    let scope = Scope {
        employee: None,
        entity: Some(entity),
        before: Some(month),
    };
    Ok(open_sum(&find(module, tx, scope).await?))
}

/// The open rows of one person, for his final settlement: he may never be in a run again. None = nothing. No permission check: the caller
/// checks its own.
pub async fn sum_of_person(
    module: &Payroll,
    tx: &mut TenantTx,
    employee: Uuid,
) -> Result<Option<LateUnpaidLeaveSum>, AppError> {
    let scope = Scope {
        employee: Some(employee),
        ..Scope::default()
    };
    let sum = open_sum(&find(module, tx, scope).await?);
    Ok((sum.count > 0).then_some(sum))
}

fn open_sum(found: &[Found]) -> LateUnpaidLeaveSum {
    let open = found.iter().filter(|one| one.left.is_none());
    LateUnpaidLeaveSum::of(open.map(|one| one.amount))
}

async fn one_row(
    module: &Payroll,
    tx: &mut TenantTx,
    (run, employee): (Uuid, Uuid),
) -> Result<Found, AppError> {
    let scope = Scope {
        employee: Some(employee),
        ..Scope::default()
    };
    let found = find(module, tx, scope).await?;
    let mut found = found.into_iter().filter(|one| one.run_id == run);
    found.next().ok_or_else(AppError::not_found)
}

/// Whoever may manage runs, and not about himself. Its row lock puts this and the corrections of the run one after the other.
async fn may_decide(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    (run, employee): (Uuid, Uuid),
) -> Result<(), AppError> {
    caller.require(tx, RUN_MANAGE).await?;
    if own_record(tx, caller, &[employee]).await?.is_some() {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "Somebody else has to do this for your own salary.".to_owned(),
            details: vec![field_error("employee_id", "OWN_RECORD")],
        });
    }
    lock_status(tx, run).await?;
    Ok(())
}

/// Needs `payroll.run.manage`. Leaves a row of [`list`] as it was paid. 404 no such row; 403 `employee_id` OWN_RECORD; 400 `reason` LENGTH;
/// 409 `check` CHANGED (other days or another amount than were read), `state` LEFT (somebody left it already). Audited, without the reason.
pub async fn leave(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    place: (Uuid, Uuid),
    input: &LateUnpaidLeaveInput,
) -> Result<LateUnpaidLeave, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    may_decide(&mut tx, caller, place).await?;
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let row = one_row(module, &mut tx, place).await?;
    if row.check != input.check {
        return Err(conflict(
            "The days or the amount changed since you looked: look at the row again.",
            "check",
            "CHANGED",
        ));
    }
    if row.left.is_some() {
        return Err(conflict("Somebody left this row already.", "state", "LEFT"));
    }
    let by = caller.principal.membership_id;
    // One that was about other days or another amount.
    end(&mut tx, place, by).await?;
    let days_x100: i64 = row
        .days
        .iter()
        .map(|day| day.right_x100 - day.taken_x100)
        .sum();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_late_leave_left (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, left_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(place.0)
    .bind(place.1)
    .bind(i32::try_from(days_x100).map_err(|_| AppError::internal())?)
    .bind(row.amount)
    .bind(&row.check)
    .bind(reason)
    .bind(by)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("leave a late unpaid leave as it was paid"))?;
    let after = json!({ "run_id": place.0, "employee_id": place.1, "days_x100": days_x100, "amount": row.amount });
    record(&mut tx, caller, meta, (LATE_LEAVE_LEFT, id), after).await?;
    finish(module, tx, caller, place).await
}

/// Needs `payroll.run.manage`. Takes [`leave`] back: the row is open again. 404 no such row, or nobody left it; 403 `employee_id`
/// OWN_RECORD. Audited.
pub async fn take_back(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    place: (Uuid, Uuid),
) -> Result<LateUnpaidLeave, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    may_decide(&mut tx, caller, place).await?;
    let ended = end(&mut tx, place, caller.principal.membership_id).await?;
    let id = ended.ok_or_else(AppError::not_found)?;
    let after = json!({ "run_id": place.0, "employee_id": place.1, "taken_back": true });
    record(&mut tx, caller, meta, (LATE_LEAVE_TAKEN_BACK, id), after).await?;
    finish(module, tx, caller, place).await
}

async fn end(
    tx: &mut TenantTx,
    (run, employee): (Uuid, Uuid),
    by: Uuid,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "UPDATE payroll_late_leave_left SET ended_at = clock_timestamp(), ended_by_membership_id = $4 \
         WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3 AND ended_at IS NULL RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run)
    .bind(employee)
    .bind(by)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("end what was left of a late unpaid leave"))
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (action, id): (Action, Uuid),
    after: serde_json::Value,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "payroll_late_unpaid_leave",
            entity_id: Some(id),
            before: None,
            after: Some(after),
        },
    )
    .await?;
    Ok(())
}

async fn finish(
    module: &Payroll,
    mut tx: TenantTx,
    caller: &Caller<'_>,
    place: (Uuid, Uuid),
) -> Result<LateUnpaidLeave, AppError> {
    let row = one_row(module, &mut tx, place).await?;
    let mut row = shown(module, &mut tx, caller, vec![row]).await?;
    tx.commit().await?;
    row.pop().ok_or_else(AppError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nov(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
    }

    fn at(day: i64) -> DateTime<Utc> {
        DateTime::UNIX_EPOCH + chrono::Duration::days(day)
    }

    fn unpaid(days: (u32, u32), decided: i64, taken_back: Option<i64>) -> UnpaidLeave {
        UnpaidLeave {
            employee_id: Uuid::nil(),
            start: nov(days.0),
            end: nov(days.1),
            day_x100: DAY_X100,
            approved: taken_back.is_none(),
            decided_at: at(decided),
            cancelled_at: taken_back.map(at),
        }
    }

    /// The salary took the leave of the moment 10: later ones are missing, one taken back later is too much, and one that was taken back
    /// and asked for again is the same.
    #[test]
    fn only_days_that_changed_since_the_salary_are_named() {
        let whole = (nov(1), nov(30));
        let told = |leaves: &[UnpaidLeave], days| -> Vec<(NaiveDate, i64, i64)> {
            changed_days(leaves, days, at(10))
                .iter()
                .map(|one| (one.date.as_naive(), one.taken_x100, one.right_x100))
                .collect()
        };
        assert!(told(&[unpaid((3, 5), 9, None)], whole).is_empty());
        let late = unpaid((29, 30), 11, None);
        let both = [(nov(29), 0, 100), (nov(30), 0, 100)];
        assert_eq!(told(std::slice::from_ref(&late), whole), both);
        // He left on the 29th.
        assert_eq!(
            told(std::slice::from_ref(&late), (nov(1), nov(29))),
            [(nov(29), 0, 100)]
        );
        let back = unpaid((4, 4), 9, Some(12));
        assert_eq!(
            told(&[back.clone(), late], whole),
            [(nov(4), 100, 0), (nov(29), 0, 100), (nov(30), 0, 100)]
        );
        assert!(told(&[back, unpaid((4, 4), 13, None)], whole).is_empty());
        // Approved and taken back after the salary, or both before it.
        assert!(told(&[unpaid((6, 6), 11, Some(12))], whole).is_empty());
        assert!(told(&[unpaid((6, 6), 8, Some(9))], whole).is_empty());
        // The second half of a day whose first half was taken.
        let half = |decided| UnpaidLeave {
            day_x100: 50,
            ..unpaid((9, 9), decided, None)
        };
        assert_eq!(told(&[half(9), half(11)], whole), [(nov(9), 50, 100)]);
    }

    /// 6 000.00: a day is 200.00, half a day 100.00. By the calendar never more than a thirtieth.
    #[test]
    fn a_day_costs_what_the_month_would_have_taken() {
        let price = DayPrice::default();
        assert_eq!(cost(300, 600_000, None, price), Some(60_000));
        assert_eq!(cost(-50, 600_000, None, price), Some(-10_000));
        assert_eq!(cost(0, 600_000, None, price), Some(0));
        let day = |taken_x100, right_x100| LateUnpaidLeaveDay {
            date: CivilDate::from_naive(nov(30)),
            taken_x100,
            right_x100,
        };
        // A whole month of 31 days costs no more than it paid (q1158-2).
        let his = Employment {
            first_day: CivilDate::from_naive(nov(1)),
            last_day: CivilDate::from_naive(nov(30)),
            monthly_wage: 600_000,
            days_wage: None,
            days_of_thirty: None,
        };
        assert_eq!(cost(3_100, 600_000, None, price), Some(620_000));
        assert_eq!(most(None, Some(&his), 650_000), 600_000);
        assert_eq!(most(None, Some(&his), 250_000), 250_000);
        assert_eq!(most(None, None, 250_000), 250_000);
        // No wage is known.
        assert_eq!(worth(&[day(0, 100)], None, None, price), None);
        assert_ne!(
            mark(&[day(0, 100)], &[], Some(-20_000)).unwrap(),
            mark(&[day(0, 50)], &[], Some(-20_000)).unwrap()
        );
    }

    /// The lock was at the moment 10. A day that became leave is named only when the payslip took something for days; one that is no leave
    /// any more and one of sick leave always are; a day of unpaid leave is on its own list.
    #[test]
    fn the_days_of_paid_leave_are_those_whose_pay_may_be_wrong() {
        let whole = (nov(1), nov(30));
        let paid = |days, decided, taken_back, tiered| PaidLeave {
            leave: unpaid(days, decided, taken_back),
            tiered,
        };
        let told = |leaves: &[PaidLeave], took_days| -> Vec<(NaiveDate, i64, i64)> {
            changed_paid_days(leaves, whole, at(10), &[], took_days)
                .iter()
                .map(|one| (one.date.as_naive(), one.then_x100, one.now_x100))
                .collect()
        };
        let late = paid((3, 3), 11, None, false);
        assert!(told(std::slice::from_ref(&late), false).is_empty());
        assert_eq!(told(std::slice::from_ref(&late), true), [(nov(3), 0, 100)]);
        let back = paid((4, 4), 9, Some(12), false);
        assert_eq!(told(std::slice::from_ref(&back), false), [(nov(4), 100, 0)]);
        assert_eq!(
            told(&[paid((5, 5), 11, None, true)], false),
            [(nov(5), 0, 100)]
        );
        // His annual leave became sick leave.
        let sick = paid((4, 4), 12, None, true);
        assert_eq!(told(&[back.clone(), sick], false), [(nov(4), 100, 100)]);
        // Shortened: the version before is taken back, and the leave has its new last day.
        let (before, now) = (
            paid((8, 10), 9, Some(12), false),
            paid((8, 8), 12, None, false),
        );
        assert_eq!(
            told(&[before, now], false),
            [(nov(9), 100, 0), (nov(10), 100, 0)]
        );
        let other = LateUnpaidLeaveDay {
            date: CivilDate::from_naive(nov(4)),
            taken_x100: 0,
            right_x100: 100,
        };
        assert!(changed_paid_days(&[back], whole, at(10), &[other], true).is_empty());
    }
}
