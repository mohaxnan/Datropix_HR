//! The salary up to the last working day, paid by the final settlement (T-0290 S-F1, migration 0176).
//!
//! - **Which months.** Those after his latest payslip in a sent or locked run, up to the month of the last working day. Without such a payslip,
//!   from the first run of his pay group or the month he was hired on. None while his group never had a run: its salaries are not paid here.
//! - **The amount is that of a run.** The month is really calculated ([`calculate_up_to`]), for him alone and as if he had already left, in a
//!   savepoint that is undone. So his part of the month, absence, overtime, unpaid leave, social insurance, penalties, custody
//!   charges, court holds and their limits and order are those of a run. His open run of the month is used with what was entered for him. A loan
//!   instalment takes its room under the limits as in a run, but its line is left out: the settlement takes the whole loan.
//! - **Attendance** is the confirmed monthly sheet. While that one is open, the confirmed sheet of the settlement. Else nothing of it counts,
//!   and that is said. When the sheet of the settlement was dismissed (T-0326), nothing of its days counts from any source: neither what they
//!   add nor what they take. Overtime that is recorded and in no amount is said ([`SettlementSalaryMonth::overtime_unpaid_minutes`]).
//!   Changed days of earlier months are not here: [`crate::settlement_differences`].
//! - **Closed meanwhile.** A run that is sent or locked without him while a sent settlement has the month ends nothing: that month stands
//!   in the settlement as it was sent, for no calculation opens a closed month again ([`closed_since`] says so). Only while its penalties and
//!   custody charges are still open for what it takes of them: otherwise it is RUN_CLOSED, and the settlement goes back to DRAFT (q1138-12).
//! - **One day, one payment.** From the sending on, the days stand in `payroll_settled_days`: no run has him in their months
//!   ([`crate::pay_groups::crew`]), and the database refuses to lock one that has. Sending holds the open runs first, then reads the payslips,
//!   then claims. A run that was sent with him keeps him, and the settlement does not pay that month.
//! - **The approval** works the months out again. Another amount sends the settlement back; else each penalty and charge in them is
//!   deducted ([`settle`]).
//!
//! Only a run can pay corrections of earlier payslips, months since he joined and given-back penalties: a month with one of them has the
//! problem OTHER_AMOUNTS. What a run paid after the last working day is only said.
//!
//! **Approved business trips and flight tickets** are never in a month (q1138-9): the settlement names them and HR takes each into it
//! ([`crate::trip_pay::take`]). The sending frees what the open runs of its months still carry ([`claim`]). A
//! run that was locked before keeps its own, for it may have paid them: then the month has OTHER_AMOUNTS, and left out it is paid by that run
//! together with them (q1181-1). One of these items typed by hand into
//! the open run is an entry like any other and paid with the month; [`KeptSalaryMonth::typed_requests`] lets the settlement warn.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, Money};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::attendance_month::{Basis, DaySet, Leaver};
use crate::calc::{LineKind, PayLine};
use crate::corrections::month_text;
use crate::payslips::{
    PRINTED_WORDS, PayComponentName, Payslip, PayslipSource, PayslipSourceKind, name_components,
    payslips_of,
};
use crate::runs::{RunStatus, calculate_up_to, insert_run};
use crate::sending::PayrollSendingStopCode;
use crate::time_locks::{busy, is_lock_not_available};
use crate::trip_pay::SalaryHere;
use crate::windows::{Span, after, month_end};
use crate::{Payroll, conflict, field_error, invalid, query_failed};

/// 409 `month`: the month is not one the settlement can decide about.
pub const NOT_IN_SETTLEMENT: &str = "NOT_IN_SETTLEMENT";

const MIN_REASON: usize = 10;
const MAX_REASON: usize = 300;

/// What becomes of a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSalaryMonthState {
    /// No run paid it: the settlement does.
    Unpaid,
    /// The month was skipped: it is paid here only after PAY.
    Skipped,
    /// A run that was sent or approved has him and pays it: the settlement does not.
    RunNotLocked,
    /// A run paid days after the last working day: only said, nothing is taken back.
    PaidTooLong,
    /// The same of a run that was sent or approved and is not locked: nothing is paid yet, and the run can be returned (q1163-3).
    SentRunTooLong,
}

/// Why the settlement cannot pay a month as it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSalaryProblem {
    /// No contract covers the month.
    NoContract,
    /// A formula of his pay cannot be worked out.
    FormulaStopped,
    /// He belonged to another legal entity then, which owes him the month.
    OtherLegalEntity,
    /// The run of the month was sent or locked without him.
    RunClosed,
    /// The deductions entered for him are above what may be taken of a month, or need his consent: change them as for a run.
    OverLimit,
    /// Something waits for him in the month that only a run can pay.
    OtherAmounts,
    /// The payroll calculation refuses the month; a run of it would be refused as well.
    NotCalculated,
}

/// What somebody decided about a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSalaryDecision {
    Pay,
    /// Not here, with a reason: a payroll run that covers him pays it.
    LeaveOut,
}

/// Where the attendance of a month comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSalaryAttendance {
    /// The confirmed monthly sheet.
    MonthlySheet,
    /// The confirmed sheet of the settlement.
    SettlementSheet,
    /// What is recorded: his pay group takes it without a sheet.
    Records,
    /// Nobody confirmed the days: nothing is added or taken off for attendance.
    NotReviewed,
    /// The sheet of the settlement was dismissed: it goes on without them.
    LeftOut,
    /// His pay group takes nothing from attendance.
    NotUsed,
}

/// One month of the salary up to the last working day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSalaryMonth {
    /// `YYYY-MM`.
    pub month: String,
    /// The run of that month of his pay group; null when none was opened.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_id: Option<Uuid>,
    /// The first day of his employment in the month. With PAID_TOO_LONG and SENT_RUN_TOO_LONG the day after the last working day.
    pub from: CivilDate,
    /// The last day that is paid. With PAID_TOO_LONG and SENT_RUN_TOO_LONG the last day of the month the run paid.
    pub to: CivilDate,
    pub state: SettlementSalaryMonthState,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<SettlementSalaryProblem>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision: Option<SettlementSalaryDecision>,
    /// Why it is left out. Free text by HR: never logged or audited.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// The `amount` is in the net of the settlement.
    pub counts: bool,
    /// The days paid, of `month_days`.
    pub paid_days: i64,
    /// How many days the month is paid as, by the day rules of his pay group.
    pub month_days: i64,
    pub attendance: SettlementSalaryAttendance,
    /// The last day whose attendance counts; null when none does.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub attendance_to: Option<CivilDate>,
    /// The lines of a payslip of that month, without those of his loans.
    pub lines: Vec<PayLine>,
    /// The company's names of the codes in `lines` that are its own, as they were at the calculation (those of a payslip).
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub component_names: Vec<PayComponentName>,
    /// The words of ours the other lines are named with: `words` of a payslip's facts.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub words: u8,
    /// What a court hold keeps of this month; it is a line of `lines`.
    pub held_amount: Money,
    /// Penalties and custody charges that the limits of a month did not let through: not in `amount`, still open.
    pub kept_back: Money,
    /// Overtime and additions his pay group pays by hand: not in `amount`.
    pub outside_amount: Money,
    /// Overtime recorded in the month that is in no amount, less what was entered by hand; 0 in a month calculated before this existed.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overtime_unpaid_minutes: i64,
    /// The run of the month was locked once and its bank file was exported, then it was reopened: make sure that the bank did not pay him.
    pub bank_file_exported: bool,
    /// Halalas: the earnings less the deductions of `lines`. Below zero it is taken.
    pub amount: i64,
}

/// A month as the settlement keeps it: with the records behind its deductions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptSalaryMonth {
    #[serde(flatten)]
    pub month: SettlementSalaryMonth,
    /// The penalties and the custody charges in `lines`, each with its amount: what [`settle`] deducts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taken: Vec<PayslipSource>,
    /// The items of trips and tickets that somebody typed by hand into the run of the month, in the salary or outside it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub typed_requests: Vec<String>,
}

/// What the settlement does with one month.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSalaryMonthInput {
    pub decision: SettlementSalaryDecision,
    /// LEAVE_OUT only, and required there: 10 to 300 characters after trimming.
    pub reason: Option<String>,
    /// The `amount` of the month the caller saw. Another one by now: 409 AMOUNTS_CHANGED.
    pub seen_amount: i64,
}

/// The months of whom, until when, with what was decided about them.
pub struct Asked<'a> {
    pub employee: Uuid,
    pub last_day: NaiveDate,
    /// The attendance sheet of the settlement is confirmed for the days of today.
    pub reviewed: bool,
    /// The days of its attendance sheet, when it was dismissed, each with the minutes of overtime it had then.
    pub left_out: &'a [(NaiveDate, i64)],
    /// The months as they stand in the settlement: their decisions are kept.
    pub before: &'a [KeptSalaryMonth],
    /// The settlement, once it is sent: it has the days of the months of `before` that count.
    pub sent: Option<Uuid>,
}

impl SettlementSalaryMonth {
    /// The settlement may pay it or leave it out.
    fn can_be_decided(&self) -> bool {
        matches!(
            self.state,
            SettlementSalaryMonthState::Unpaid | SettlementSalaryMonthState::Skipped
        )
    }

    /// Nobody left it out, and it cannot be paid as it stands.
    pub fn is_stuck(&self) -> bool {
        self.problem.is_some()
            && self.can_be_decided()
            && self.decision != Some(SettlementSalaryDecision::LeaveOut)
            && (self.state == SettlementSalaryMonthState::Unpaid
                || self.decision == Some(SettlementSalaryDecision::Pay))
    }

    fn is_paid_here(&self) -> bool {
        self.problem.is_none()
            && match self.state {
                SettlementSalaryMonthState::Unpaid => {
                    self.decision != Some(SettlementSalaryDecision::LeaveOut)
                }
                SettlementSalaryMonthState::Skipped => {
                    self.decision == Some(SettlementSalaryDecision::Pay)
                }
                _ => false,
            }
    }
}

// --- which months ---------------------------------------------------------------------------------

/// A sent, approved or locked run that has his payslip.
#[derive(Debug, Clone, sqlx::FromRow)]
struct PaidRun {
    id: Uuid,
    period_start: NaiveDate,
    period_end: NaiveDate,
    status: String,
    /// The last day of the month it paid.
    paid_to: NaiveDate,
}

async fn paid_runs(tx: &mut TenantTx, employee: Uuid) -> Result<Vec<PaidRun>, AppError> {
    sqlx::query_as(
        "SELECT r.id, r.period_start, r.period_end, r.status, \
                COALESCE((p.facts->'employment'->>'last_day')::date, r.period_end) AS paid_to \
         FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.employee_id = $2 AND NOT r.is_trial AND r.status IN ('REVIEWED', 'APPROVED', 'LOCKED') \
         ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the runs that paid a leaver"))
}

/// The run of one pay group and month.
#[derive(Debug, Clone, sqlx::FromRow)]
struct RunOfMonth {
    id: Uuid,
    status: String,
    is_trial: bool,
    bank_file: bool,
}

async fn run_of(
    tx: &mut TenantTx,
    (entity, group): (Uuid, Uuid),
    month: NaiveDate,
) -> Result<Option<RunOfMonth>, AppError> {
    sqlx::query_as(
        "SELECT id, status, is_trial, wps_exported_at IS NOT NULL AS bank_file FROM payroll_runs \
         WHERE tenant_id = $1 AND legal_entity_id = $2 AND pay_group_id = $3 AND period_start = $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(group)
    .bind(month)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the run of a month of a leaver"))
}

fn first_of(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap_or(day)
}

/// The legal entity and the pay group that pay `person` in the month starting `month`, at most until `last_day`.
async fn payer(
    tx: &mut TenantTx,
    person: &EmployeeFacts,
    month: NaiveDate,
    last_day: NaiveDate,
) -> Result<(Uuid, Uuid), AppError> {
    let day = month_end(month).min(last_day);
    let entity = people::entities::entity_on(tx, person, day).await?;
    let group = crate::for_settlement::pay_group_on(tx, person.id, entity, day).await?;
    Ok((entity, group))
}

/// The first month his salary can be open: see the module docs. None: none can.
async fn first_month(
    tx: &mut TenantTx,
    person: &EmployeeFacts,
    paid: &[PaidRun],
    last_day: NaiveDate,
) -> Result<Option<NaiveDate>, AppError> {
    let last = first_of(last_day);
    let latest = paid.iter().rfind(|run| run.period_start <= last);
    if let Some(latest) = latest {
        return Ok(Some(after(latest.period_start)));
    }
    let (_, group) = payer(tx, person, last, last_day).await?;
    let first: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT min(period_start) FROM payroll_runs WHERE tenant_id = $1 AND pay_group_id = $2 AND NOT is_trial",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the first run of a pay group"))?;
    Ok(first.map(|first| first.max(first_of(person.hire_date))))
}

/// A month without an amount.
fn without_amount(
    (month, from, to): (NaiveDate, NaiveDate, NaiveDate),
    run: Option<Uuid>,
    state: SettlementSalaryMonthState,
    problem: Option<SettlementSalaryProblem>,
) -> KeptSalaryMonth {
    KeptSalaryMonth {
        month: SettlementSalaryMonth {
            month: month_text(month),
            run_id: run,
            from: CivilDate::from_naive(from),
            to: CivilDate::from_naive(to),
            state,
            problem,
            decision: None,
            reason: None,
            counts: false,
            paid_days: 0,
            month_days: 0,
            attendance: SettlementSalaryAttendance::NotUsed,
            attendance_to: None,
            lines: Vec::new(),
            component_names: Vec::new(),
            words: PRINTED_WORDS,
            held_amount: Money::from_halalas(0),
            kept_back: Money::from_halalas(0),
            outside_amount: Money::from_halalas(0),
            overtime_unpaid_minutes: 0,
            bank_file_exported: false,
            amount: 0,
        },
        taken: Vec::new(),
        typed_requests: Vec::new(),
    }
}

/// A month to calculate.
struct Open {
    /// Where it stands in the answer.
    at: usize,
    month: NaiveDate,
    payer: (Uuid, Uuid),
    run: Option<RunOfMonth>,
    leaver: Leaver,
}

/// The months of the salary of `asked` that no run has paid, calculated as a run calculates them, oldest first; and the runs that pay or paid
/// days of his after that. Writes nothing. 409 `month` PAYROLL_BUSY while one of the runs is being processed.
pub async fn months(
    module: &Payroll,
    tx: &mut TenantTx,
    asked: &Asked<'_>,
) -> Result<Vec<KeptSalaryMonth>, AppError> {
    let Some(person) = people::directory::employee_facts(tx, asked.employee).await? else {
        return Ok(Vec::new());
    };
    let last_day = asked.last_day;
    let last = first_of(last_day);
    let paid = paid_runs(tx, person.id).await?;
    let mut found: Vec<KeptSalaryMonth> = Vec::new();
    for run in &paid {
        let days = (
            run.period_start,
            run.period_start.max(person.hire_date),
            run.period_end.min(last_day),
        );
        let is_locked = run.status == RunStatus::Locked.db_value();
        if run.paid_to > last_day {
            let from = last_day
                .succ_opt()
                .unwrap_or(last_day)
                .max(run.period_start);
            let days = (run.period_start, from, run.paid_to);
            let state = if is_locked {
                SettlementSalaryMonthState::PaidTooLong
            } else {
                SettlementSalaryMonthState::SentRunTooLong
            };
            found.push(without_amount(days, Some(run.id), state, None));
        } else if !is_locked {
            let state = SettlementSalaryMonthState::RunNotLocked;
            found.push(without_amount(days, Some(run.id), state, None));
        }
    }
    let mut open = Vec::new();
    let mut standing = Vec::new();
    let home = payer(tx, &person, last, last_day).await?;
    let first = first_month(tx, &person, &paid, last_day).await?;
    let days: Vec<NaiveDate> = asked.left_out.iter().map(|(day, _)| *day).collect();
    let left_out = DaySet::of(&days).ok_or_else(AppError::internal)?;
    let months = std::iter::successors(first, |month| Some(after(*month)));
    for month in months.take_while(|month| *month <= last) {
        let days = (
            month,
            month.max(person.hire_date),
            month_end(month).min(last_day),
        );
        let payer = payer(tx, &person, month, last_day).await?;
        let run = run_of(tx, payer, month).await?;
        let run_id = run.as_ref().filter(|run| !run.is_trial).map(|run| run.id);
        let status = run.as_ref().and_then(|run| RunStatus::from_db(&run.status));
        // Sent or locked without him while this settlement has the month: nothing of it can be calculated any more, and what was sent stands.
        if let Some(kept) = of_sent(asked, month).filter(|_| status.is_some_and(is_closed)) {
            standing.push((found.len(), days, run_id));
            found.push(kept.clone());
            continue;
        }
        let unpaid = SettlementSalaryMonthState::Unpaid;
        if payer.0 != home.0 {
            let problem = Some(SettlementSalaryProblem::OtherLegalEntity);
            found.push(without_amount(days, run_id, unpaid, problem));
            continue;
        }
        let state = match status {
            // Nobody knew him when it was locked: the settlement asks for that month in `owed_months`.
            Some(RunStatus::Locked) if paid.is_empty() => continue,
            Some(closed) if is_closed(closed) => {
                let problem = Some(SettlementSalaryProblem::RunClosed);
                found.push(without_amount(days, run_id, unpaid, problem));
                continue;
            }
            Some(RunStatus::Skipped) => SettlementSalaryMonthState::Skipped,
            _ => unpaid,
        };
        open.push(Open {
            at: found.len(),
            month,
            payer,
            run,
            leaver: Leaver {
                employee: person.id,
                last_day: days.2,
                is_last: month == last,
                // The sheet of a settlement has the days from the month before its last one on.
                reviewed: asked.reviewed && after(month) >= last,
                left_out,
            },
        });
        found.push(without_amount(days, run_id, state, None));
    }
    let stands = still_standing(tx, person.id, &standing, &mut found).await?;
    for one in &mut found {
        let month = &mut one.month;
        let before = asked.before.iter().map(|kept| &kept.month);
        let decided = before
            .filter(|kept| kept.month == month.month && kept.can_be_decided())
            .find(|_| month.can_be_decided());
        if let Some(kept) = decided {
            month.decision = kept.decision;
            month.reason.clone_from(&kept.reason);
        }
    }
    if !open.is_empty() {
        let taken = asked.sent.map(|settlement| (settlement, stands.as_slice()));
        let overtime =
            calculate_all(module, tx, asked.last_day, (&open, taken), &mut found).await?;
        if stands.iter().all(|one| !leaves_out(one)) {
            // A run that was locked since counted its days as its own sheet has them.
            let counted = crate::for_settlement::counted_by_runs(tx, person.id).await?;
            let by_a_run = |day: NaiveDate| {
                counted
                    .iter()
                    .any(|(first, last)| (*first..=*last).contains(&day))
            };
            let left_out = asked.left_out.iter().filter(|(day, _)| !by_a_run(*day));
            let left_out = left_out.map(|(_, minutes)| minutes).sum();
            say_the_rest(&mut found, &overtime, left_out);
        }
    }
    found.sort_by(|a, b| a.month.month.cmp(&b.month.month));
    Ok(found)
}

/// The overtime of a month that was calculated.
struct Overtime {
    /// Where the month is in the answer.
    at: usize,
    /// Minutes that attendance recorded and did not pay.
    recorded: i64,
    /// Minutes typed by hand.
    typed: i64,
}

fn leaves_out(one: &KeptSalaryMonth) -> bool {
    one.month.attendance == SettlementSalaryAttendance::LeftOut
}

/// Of the overtime `left_out` of a dismissed sheet, what no month knows is said with the last month that leaves days out: a monthly sheet that
/// was confirmed since may end before these days, or refuse their overtime (pure).
fn say_the_rest(found: &mut [KeptSalaryMonth], overtime: &[Overtime], left_out: i64) {
    let months: Vec<&Overtime> = overtime
        .iter()
        .filter(|one| found.get(one.at).is_some_and(leaves_out))
        .collect();
    let known: i64 = months.iter().map(|one| one.recorded).sum();
    if let Some(last) = months.last()
        && let Some(one) = found.get_mut(last.at)
    {
        let recorded = last.recorded + (left_out - known).max(0);
        one.month.overtime_unpaid_minutes = (recorded - last.typed).max(0);
    }
}

/// A run in `status` has its month for good: it was sent, and what it pays is calculated no more.
fn is_closed(status: RunStatus) -> bool {
    matches!(
        status,
        RunStatus::Locked | RunStatus::Approved | RunStatus::Reviewed
    )
}

/// A month that stands as it was sent: where it is in the answer, its days and its run.
type Standing = (usize, (NaiveDate, NaiveDate, NaiveDate), Option<Uuid>);

/// Those of the `standing` months whose penalties and custody charges are all still open for what the standing months together take of them. The
/// others become RUN_CLOSED in `found`: the confirmation could not deduct them (q1138-12).
async fn still_standing(
    tx: &mut TenantTx,
    employee: Uuid,
    standing: &[Standing],
    found: &mut [KeptSalaryMonth],
) -> Result<Vec<KeptSalaryMonth>, AppError> {
    let mut taken: HashMap<Uuid, i64> = HashMap::new();
    for source in standing
        .iter()
        .filter_map(|(at, ..)| found.get(*at))
        .flat_map(|one| &one.taken)
    {
        *taken.entry(source.record_id).or_default() += source.amount.unwrap_or(0);
    }
    if !taken.is_empty() {
        let ids: Vec<Uuid> = taken.keys().copied().collect();
        let mut open = discipline::payroll::open_amounts(tx, employee, &ids).await?;
        open.extend(custody::payroll::open_amounts(tx, employee, &ids).await?);
        taken.retain(|id, amount| open.get(id).is_none_or(|open| open < amount));
    }
    let mut stands = Vec::new();
    for (at, days, run) in standing {
        let Some(one) = found.get_mut(*at) else {
            return Err(AppError::internal());
        };
        if one
            .taken
            .iter()
            .any(|source| taken.contains_key(&source.record_id))
        {
            let state = one.month.state;
            let problem = Some(SettlementSalaryProblem::RunClosed);
            *one = without_amount(*days, *run, state, problem);
        } else {
            stands.push(one.clone());
        }
    }
    Ok(stands)
}

/// Is the run of one of the `months` that count sent or locked by now? It was open when their settlement was sent, so such a month was not
/// calculated again since (q1138-13).
pub async fn closed_since(
    tx: &mut TenantTx,
    employee: Uuid,
    months: &[KeptSalaryMonth],
) -> Result<bool, AppError> {
    let runs = his_runs(tx, employee, months).await?;
    if runs.is_empty() {
        return Ok(false);
    }
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND id = ANY($2) AND status IN ('REVIEWED', 'APPROVED', 'LOCKED'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("see whether the run of a settled month is closed"))
}

/// `month` as it was sent, when the sent settlement of `asked` pays it.
fn of_sent<'a>(asked: &Asked<'a>, month: NaiveDate) -> Option<&'a KeptSalaryMonth> {
    asked.sent?;
    let text = month_text(month);
    let mut counting = asked.before.iter().filter(|one| one.month.counts);
    counting.find(|one| one.month.month == text)
}

// --- the amounts ----------------------------------------------------------------------------------

/// Calculates the `open` months one after the other in a savepoint that is undone. What a month that counts takes is taken before the next
/// one is calculated; that of the months of a sent settlement that stand (`taken`) before all of them.
async fn calculate_all(
    module: &Payroll,
    tx: &mut TenantTx,
    last_day: NaiveDate,
    (open, taken): (&[Open], Option<(Uuid, &[KeptSalaryMonth])>),
    found: &mut [KeptSalaryMonth],
) -> Result<Vec<Overtime>, AppError> {
    // Before the savepoint: undoing it would let go of a lock that was taken after it (q1116-1).
    crate::gosi::hold_rates(tx).await?;
    crate::ensure_setup(tx).await?;
    sqlx::query("SAVEPOINT payroll_last_salary")
        .execute(&mut **tx)
        .await
        .map_err(query_failed("open the savepoint of a last salary"))?;
    let done = calculate_each(module, tx, last_day, (open, taken), found).await;
    // After a failed statement too: then only this is accepted.
    sqlx::query("ROLLBACK TO SAVEPOINT payroll_last_salary")
        .execute(&mut **tx)
        .await
        .map_err(query_failed("undo the calculation of a last salary"))?;
    sqlx::query("RELEASE SAVEPOINT payroll_last_salary")
        .execute(&mut **tx)
        .await
        .map_err(query_failed("close the savepoint of a last salary"))?;
    done
}

async fn calculate_each(
    module: &Payroll,
    tx: &mut TenantTx,
    last_day: NaiveDate,
    (open, taken): (&[Open], Option<(Uuid, &[KeptSalaryMonth])>),
    found: &mut [KeptSalaryMonth],
) -> Result<Vec<Overtime>, AppError> {
    let Some(employee) = open.first().map(|one| one.leaver.employee) else {
        return Ok(Vec::new());
    };
    let tenant = *tx.tenant().tenant_id.as_uuid();
    hold_runs(
        tx,
        open.iter()
            .filter_map(|one| Some(one.run.as_ref()?.id))
            .collect(),
    )
    .await?;
    // His contract, his days, his leave and his attendance end on his last day, as in a run after he left.
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(employee)
    .bind(last_day)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("end an employment for a last salary"))?;
    let runs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND status IN ('DRAFT', 'CALCULATED')",
    )
    .bind(tenant)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the open runs"))?;
    discipline::payroll::release_of(tx, employee, &runs).await?;
    custody::payroll::release_of(tx, employee, &runs).await?;
    loans::payroll::release_of(tx, employee, &runs).await?;
    if let Some((settlement, months)) = taken {
        // `still_standing` asked whether they are open. One given up just now is found at the confirmation, which takes them for good.
        let _all_open = settle(tx, (settlement, employee), months).await?;
    }
    let mut overtime = Vec::new();
    for one in open {
        let run = opened(tx, one).await?;
        // Before the calculation, which takes them off the run.
        let keeps_request = crate::trip_pay::keeps_one(tx, run, employee).await?;
        let basis = Basis {
            leaver: Some(one.leaver),
            ..Basis::default()
        };
        // Boxed: the calculation is a large future.
        let calculated = Box::pin(calculate_up_to(module, tx, run, basis)).await;
        let Some(kept) = found.get_mut(one.at) else {
            return Err(AppError::internal());
        };
        match calculated {
            Ok(_) => overtime.extend(read_payslip(tx, run, one, kept).await?),
            Err(error) if refuses(&error) => {
                tracing::info!(code = ?error.code, "a month of a last salary could not be calculated");
                kept.month.problem = Some(SettlementSalaryProblem::NotCalculated);
            }
            Err(error) => return Err(error),
        }
        if keeps_request && kept.month.problem.is_none() {
            kept.month.problem = Some(SettlementSalaryProblem::OtherAmounts);
        }
        kept.month.counts = kept.month.is_paid_here();
        if kept.month.counts {
            discipline::payroll::confirm_run(tx, run).await?;
            custody::payroll::confirm_run(tx, run).await?;
            loans::payroll::confirm_run(tx, run).await?;
        } else {
            discipline::payroll::release_run(tx, run).await?;
            custody::payroll::release_run(tx, run).await?;
            loans::payroll::release_run(tx, run).await?;
        }
    }
    Ok(overtime)
}

/// The calculation refused the month for a reason of the month itself; a server error and a busy run are no such reason.
fn refuses(error: &AppError) -> bool {
    matches!(
        error.code,
        ErrorCode::Conflict | ErrorCode::ValidationFailed
    ) && !error
        .details
        .iter()
        .any(|detail| detail.code == loans::PAYROLL_BUSY)
}

/// Holds `runs` until the transaction, or the savepoint, ends. 409 PAYROLL_BUSY, never waits.
async fn hold_runs(tx: &mut TenantTx, runs: Vec<Uuid>) -> Result<(), AppError> {
    sqlx::query("SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = ANY($2) ORDER BY id FOR UPDATE NOWAIT")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(runs)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(or_busy("hold the runs of a last salary"))
}

fn or_busy(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        if is_lock_not_available(&error) {
            busy()
        } else {
            query_failed(what)(error)
        }
    }
}

/// The run of the month, open to be calculated: the one there is, a skipped one taken back, else a new one.
async fn opened(tx: &mut TenantTx, one: &Open) -> Result<Uuid, AppError> {
    if let Some(run) = &one.run {
        if run.status == RunStatus::Skipped.db_value() {
            sqlx::query(
                "UPDATE payroll_runs SET status = 'DRAFT', skipped_at = NULL, skip_reason = NULL \
                 WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(run.id)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("take back a skipped month for a last salary"))?;
        }
        return Ok(run.id);
    }
    let (entity, group) = one.payer;
    let days = (one.month, month_end(one.month));
    let run = insert_run(tx, entity, group, days, None)
        .await?
        // Somebody opened it just now.
        .ok_or_else(busy)?;
    crate::windows::store(tx, run, group, one.month, true).await?;
    Ok(run)
}

/// Fills `kept` from his payslip in `run`. None: he has none.
async fn read_payslip(
    tx: &mut TenantTx,
    run: Uuid,
    one: &Open,
    kept: &mut KeptSalaryMonth,
) -> Result<Option<Overtime>, AppError> {
    let mut payslips = payslips_of(tx, run, Some(one.leaver.employee)).await?;
    for payslip in &mut payslips {
        name_components(tx, payslip).await?;
    }
    let Some(payslip) = payslips.first() else {
        kept.month.problem = Some(SettlementSalaryProblem::NoContract);
        return Ok(None);
    };
    let stops = crate::sending::stops_of(tx, one.month, &payslips).await?;
    let mut problem = None;
    for stop in &stops {
        let found = match stop.code {
            PayrollSendingStopCode::ContractEnded => SettlementSalaryProblem::NoContract,
            PayrollSendingStopCode::FormulaStopped => SettlementSalaryProblem::FormulaStopped,
            PayrollSendingStopCode::DeductionsOverHalf | PayrollSendingStopCode::ConsentMissing => {
                SettlementSalaryProblem::OverLimit
            }
        };
        problem = problem.or(Some(found));
    }
    let overtime = fill(payslip, one, kept);
    kept.month.bank_file_exported = one.run.as_ref().is_some_and(|run| run.bank_file);
    let month = &mut kept.month;
    month.problem = if payslip.warnings.iter().any(|one| one == "NO_CONTRACT") {
        Some(SettlementSalaryProblem::NoContract)
    } else {
        problem
            .or_else(|| only_a_run_pays(payslip).then_some(SettlementSalaryProblem::OtherAmounts))
    };
    Ok(Some(overtime))
}

/// A line that settles something else than the month: a run holds it and gives it back when it does not pay it, a settlement does not know
/// it. An approved trip or ticket is none: the calculation for a settlement does not offer them.
fn only_a_run_pays(payslip: &Payslip) -> bool {
    payslip.lines.iter().any(|line| {
        line.correction.is_some()
            || line.earlier_month.is_some()
            || line.code == discipline::payroll::REFUND_LINE
    }) || payslip
        .facts
        .outside_run
        .iter()
        .any(|one| one.correction.is_some())
        // One against him that found no room (q1138-5).
        || payslip
            .facts
            .carried_forward
            .iter()
            .any(|one| one.code == crate::calc::CORRECTION_DEDUCTED)
}

/// The amounts of `payslip` without his loans (pure).
fn fill(payslip: &Payslip, one: &Open, kept: &mut KeptSalaryMonth) -> Overtime {
    let facts = &payslip.facts;
    let of_loan = |source: &&PayslipSource| source.record_kind == PayslipSourceKind::Loan;
    let loan_codes: HashSet<&str> = facts
        .sources
        .iter()
        .filter(of_loan)
        .map(|source| source.code.as_str())
        .collect();
    let lines: Vec<PayLine> = payslip
        .lines
        .iter()
        .filter(|line| !loan_codes.contains(line.code.as_str()))
        .cloned()
        .collect();
    let sum = |kind: LineKind| -> i64 {
        let of_kind = lines.iter().filter(|line| line.kind == kind);
        of_kind.map(|line| line.amount).sum()
    };
    let month = &mut kept.month;
    month.amount = sum(LineKind::Earning) - sum(LineKind::Deduction);
    let held = lines
        .iter()
        .filter(|line| line.code == crate::holds::LINE_CODE);
    month.held_amount = Money::from_halalas(held.map(|line| line.amount).sum());
    let kept_back = facts.carried_forward.iter().filter(|line| {
        [
            "DISCIPLINARY_DEDUCTION",
            "SUSPENSION_UNPAID",
            custody::payroll::LINE_CODE,
        ]
        .contains(&line.code.as_str())
    });
    month.kept_back = Money::from_halalas(kept_back.map(|line| line.amount).sum());
    let outside = facts.outside_run.iter().map(|one| one.amount);
    month.outside_amount = Money::from_halalas(outside.sum());
    let of_thirty = facts
        .employment
        .as_ref()
        .and_then(|employment| employment.days_of_thirty.as_ref());
    (month.paid_days, month.month_days) = match of_thirty {
        Some(days) => (days.paid, 30),
        None => (payslip.employed_days.into(), payslip.days_in_period.into()),
    };
    (month.attendance, month.attendance_to) = attendance_of(payslip, (one.month, one.leaver));
    let attendance = facts.attendance.as_ref();
    let overtime = Overtime {
        at: one.at,
        recorded: attendance.map_or(0, |attendance| attendance.overtime_waiting_minutes),
        typed: facts.overtime_minutes,
    };
    month.overtime_unpaid_minutes = (overtime.recorded - overtime.typed).max(0);
    let in_salary = lines.iter().map(|line| line.code.as_str());
    let codes = in_salary.chain(facts.outside_run.iter().map(|one| one.code.as_str()));
    kept.typed_requests = codes
        .filter(|code| crate::trip_pay::pays(code))
        .map(str::to_owned)
        .collect();
    let named = payslip.component_names.iter();
    month.component_names = named
        .filter(|name| lines.iter().any(|line| line.code == name.code))
        .cloned()
        .collect();
    month.words = facts.words;
    month.lines = lines;
    kept.taken = facts
        .sources
        .iter()
        .filter(|source| {
            source.code != discipline::payroll::REFUND_LINE
                && matches!(
                    source.record_kind,
                    PayslipSourceKind::Violation | PayslipSourceKind::CustodyCharge
                )
        })
        .cloned()
        .collect();
    overtime
}

/// Where the attendance of `payslip` came from, and its last day (pure).
fn attendance_of(
    payslip: &Payslip,
    (month, leaver): (NaiveDate, Leaver),
) -> (SettlementSalaryAttendance, Option<CivilDate>) {
    let Some(attendance) = &payslip.facts.attendance else {
        return (SettlementSalaryAttendance::NotUsed, None);
    };
    let to = payslip
        .facts
        .attendance_computed_to
        .map(|day| CivilDate::from_naive(day.as_naive().min(leaver.last_day)));
    let confirmed = |sheets: &[crate::attendance_month::PayslipSheet]| {
        !sheets.is_empty() && sheets.iter().all(|sheet| sheet.version_id.is_some())
    };
    let counted = attendance
        .window
        .as_ref()
        .map(|window| (window.from.as_naive(), window.to.as_naive()));
    let (from, to_end) = counted.unwrap_or((month, month_end(month)));
    let until = if leaver.is_last {
        leaver.last_day
    } else {
        to_end
    };
    match attendance.source {
        SheetAttendanceSource::None => (SettlementSalaryAttendance::NotUsed, None),
        // Also when the monthly sheet with these days was confirmed since (q1200-4).
        _ if leaver.left_out.touches((from, until)) => (SettlementSalaryAttendance::LeftOut, None),
        SheetAttendanceSource::Live => (SettlementSalaryAttendance::Records, to),
        SheetAttendanceSource::ConfirmedSheet if confirmed(&attendance.sheets) => {
            (SettlementSalaryAttendance::MonthlySheet, to)
        }
        SheetAttendanceSource::ConfirmedSheet if leaver.reviewed => {
            (SettlementSalaryAttendance::SettlementSheet, to)
        }
        SheetAttendanceSource::ConfirmedSheet => (SettlementSalaryAttendance::NotReviewed, None),
    }
}

// --- what the settlement does with them -----------------------------------------------------------

/// (paid, taken) by the months that count, each positive.
pub fn sums(months: &[KeptSalaryMonth]) -> (i64, i64) {
    let counting = months.iter().filter(|one| one.month.counts);
    counting.fold((0, 0), |(pay, take), one| {
        let amount = one.month.amount;
        (pay + amount.max(0), take - amount.min(0))
    })
}

/// Are the months that count, their amounts or the records behind them others now (pure)?
pub fn moved(then: &[KeptSalaryMonth], now: &[KeptSalaryMonth]) -> bool {
    let of = |months: &[KeptSalaryMonth]| {
        let counting = months.iter().filter(|one| one.month.counts);
        counting
            .map(|one| {
                let mut taken: Vec<(Uuid, Option<i64>)> = one
                    .taken
                    .iter()
                    .map(|source| (source.record_id, source.amount))
                    .collect();
                taken.sort_unstable();
                (one.month.month.clone(), one.month.amount, taken)
            })
            .collect::<Vec<_>>()
    };
    of(then) != of(now)
}

/// `months` with the decision of `input` about `month`. None: it stands already. 400 `reason` LENGTH / NOT_ALLOWED; 409 `month`
/// [`NOT_IN_SETTLEMENT`].
pub fn decide(
    months: &[KeptSalaryMonth],
    month: &str,
    input: &SettlementSalaryMonthInput,
) -> Result<Option<Vec<KeptSalaryMonth>>, AppError> {
    crate::runs::month_start(month)?;
    let reason = input.reason.as_deref().map(str::trim);
    let reason = match (input.decision, reason) {
        (SettlementSalaryDecision::Pay, None) => None,
        (SettlementSalaryDecision::Pay, Some(_)) => return Err(invalid("reason", "NOT_ALLOWED")),
        (SettlementSalaryDecision::LeaveOut, reason) => {
            let reason = reason.unwrap_or_default();
            if !(MIN_REASON..=MAX_REASON).contains(&reason.chars().count()) {
                return Err(invalid("reason", "LENGTH"));
            }
            Some(reason.to_owned())
        }
    };
    let mut months = months.to_vec();
    let Some(one) = months
        .iter_mut()
        .find(|one| one.month.month == month && one.month.can_be_decided())
    else {
        return Err(conflict(
            "This settlement does not decide about that month.",
            "month",
            NOT_IN_SETTLEMENT,
        ));
    };
    if one.month.amount != input.seen_amount {
        return Err(amounts_changed());
    }
    if one.month.decision == Some(input.decision) && one.month.reason == reason {
        return Ok(None);
    }
    one.month.decision = Some(input.decision);
    one.month.reason = reason;
    Ok(Some(months))
}

/// 409 `seen_amount` AMOUNTS_CHANGED.
pub fn amounts_changed() -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "The salary of this month is not what you saw: read the settlement again."
            .to_owned(),
        details: vec![field_error("seen_amount", "AMOUNTS_CHANGED")],
    }
}

/// Before the months of a settlement are read to be sent: holds every run that is not locked and can pay `employee` a month up to
/// `last_day`, until the transaction ends. 409 `month` PAYROLL_BUSY. Called after the attendance sheets are held and before any payslip is
/// read or loan locked.
pub async fn hold(tx: &mut TenantTx, employee: Uuid, last_day: NaiveDate) -> Result<(), AppError> {
    let Some(person) = people::directory::employee_facts(tx, employee).await? else {
        return Ok(());
    };
    let entity = people::entities::entity_on(tx, &person, last_day).await?;
    sqlx::query(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start <= $3 \
           AND period_end >= $4 AND status <> 'LOCKED' ORDER BY id FOR UPDATE NOWAIT",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(last_day)
    .bind(person.hire_date)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(or_busy("hold the runs before a settlement is sent"))
}

/// The salary that `months` pay, for the trips and tickets beside it (pure).
pub fn paid_here(months: &[KeptSalaryMonth]) -> SalaryHere {
    let counting = months.iter().filter(|one| one.month.counts);
    let days: Vec<NaiveDate> = counting.map(|one| one.month.to.as_naive()).collect();
    SalaryHere {
        to: days.iter().max().copied(),
        months: days.into_iter().map(first_of).collect(),
    }
}

/// The runs of the months that count: what they hold of his loans is the settlement's.
pub fn runs_of(months: &[KeptSalaryMonth]) -> Vec<Uuid> {
    let counting = months.iter().filter(|one| one.month.counts);
    counting.filter_map(|one| one.month.run_id).collect()
}

/// The days of the months that count.
fn days_of(months: &[KeptSalaryMonth]) -> (Vec<NaiveDate>, Vec<NaiveDate>) {
    months
        .iter()
        .filter(|one| one.month.counts)
        .map(|one| (one.month.from.as_naive(), one.month.to.as_naive()))
        .unzip()
}

/// The DRAFT `settlement` of `employee` is being sent: the days of its `months` are its own from now on, and the open runs that had him give
/// back his trips and tickets and have to be calculated again. The caller holds [`hold`] and read `months` after it.
pub async fn claim(
    tx: &mut TenantTx,
    (settlement, employee): (Uuid, Uuid),
    months: &[KeptSalaryMonth],
) -> Result<(), AppError> {
    let (from, to) = days_of(months);
    if from.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO payroll_settled_days (tenant_id, settlement_id, employee_id, work_date) \
         SELECT $1, $2, $3, day::date FROM unnest($4::date[], $5::date[]) AS span(first, last), \
                generate_series(span.first, span.last, interval '1 day') AS day",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement)
    .bind(employee)
    .bind(&from)
    .bind(&to)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("claim the days of a last salary"))?;
    // The settlement takes these instalments with the loan: the runs no longer have him (q1138-2).
    loans::payroll::release_of(tx, employee, &runs_of(months)).await?;
    let runs = his_runs(tx, employee, months).await?;
    crate::trip_pay::let_go(tx, employee, &runs).await?;
    mark(tx, &runs).await
}

/// The settlement came back to DRAFT, and the database gave its days back: the open runs of its `months` pay him again.
pub async fn release(
    tx: &mut TenantTx,
    employee: Uuid,
    months: &[KeptSalaryMonth],
) -> Result<(), AppError> {
    let runs = his_runs(tx, employee, months).await?;
    mark(tx, &runs).await
}

/// The runs of his pay groups in the months that count.
async fn his_runs(
    tx: &mut TenantTx,
    employee: Uuid,
    months: &[KeptSalaryMonth],
) -> Result<Vec<Uuid>, AppError> {
    let Some(person) = people::directory::employee_facts(tx, employee).await? else {
        return Ok(Vec::new());
    };
    let mut runs = Vec::new();
    for one in months.iter().filter(|one| one.month.counts) {
        let (month, to) = (first_of(one.month.to.as_naive()), one.month.to.as_naive());
        let payer = payer(tx, &person, month, to).await?;
        runs.extend(run_of(tx, payer, month).await?.map(|run| run.id));
    }
    Ok(runs)
}

/// Those that are calculated have to be calculated again.
async fn mark(tx: &mut TenantTx, runs: &[Uuid]) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE payroll_runs SET needs_recalculation = true \
         WHERE tenant_id = $1 AND id = ANY($2) AND status = 'CALCULATED' AND NOT needs_recalculation",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(query_failed("mark the runs of a last salary"))
}

/// The settlement is confirmed with `months`: the penalties and the custody charges in them count as deducted. False: one of them is not open for
/// its amount any more; the caller undoes everything and looks again.
pub async fn settle(
    tx: &mut TenantTx,
    (settlement, employee): (Uuid, Uuid),
    months: &[KeptSalaryMonth],
) -> Result<bool, AppError> {
    let mut held_by = Vec::new();
    let counting = months.iter().filter(|one| one.month.counts);
    for source in counting.flat_map(|one| &one.taken) {
        let (id, amount) = (source.record_id, source.amount.unwrap_or(0));
        let done = match source.record_kind {
            PayslipSourceKind::Violation => {
                let whose = (settlement, employee);
                discipline::payroll::deduct_in_settlement(tx, whose, id, amount).await?
            }
            PayslipSourceKind::CustodyCharge => {
                custody::payroll::deduct_in_settlement(tx, employee, id, amount).await?
            }
            PayslipSourceKind::Loan | PayslipSourceKind::LeaveRequest => continue,
        };
        match done {
            Some(run) => held_by.extend(run),
            None => return Ok(false),
        }
    }
    mark(tx, &held_by).await?;
    Ok(true)
}

// --- what runs ask --------------------------------------------------------------------------------

/// Everybody with a day in `from..=to` whose salary a sent or confirmed settlement pays.
pub(crate) async fn settled_between(
    tx: &mut TenantTx,
    (from, to): Span,
) -> Result<HashSet<Uuid>, AppError> {
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM payroll_settled_days \
         WHERE tenant_id = $1 AND work_date BETWEEN $2 AND $3 AND ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read whose month a settlement pays"))?;
    Ok(people.into_iter().collect())
}

/// (person, first day of the month) of every month a sent or confirmed settlement pays to one of `people`.
pub(crate) async fn settled_months(
    tx: &mut TenantTx,
    people: &[Uuid],
) -> Result<HashSet<(Uuid, NaiveDate)>, AppError> {
    let months: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT DISTINCT employee_id, date_trunc('month', work_date::timestamp)::date FROM payroll_settled_days \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(people)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the months settlements pay"))?;
    Ok(months.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, month, day).unwrap()
    }

    fn leaves_out_month(month: u32) -> KeptSalaryMonth {
        let first = day(month, 1);
        let days = (first, first, day(month, 20));
        let mut one = without_amount(days, None, SettlementSalaryMonthState::Unpaid, None);
        one.month.attendance = SettlementSalaryAttendance::LeftOut;
        one
    }

    /// q1200-4: the monthly sheet that was confirmed since ends before the days with overtime. They are still said, once, less what was typed.
    #[test]
    fn overtime_that_no_month_knows_is_said_with_the_last_one() {
        let said = |recorded: [i64; 2], typed: i64, left_out: i64| {
            let mut found = [leaves_out_month(2), leaves_out_month(3)];
            let overtime = [
                Overtime {
                    at: 0,
                    recorded: recorded[0],
                    typed: 0,
                },
                Overtime {
                    at: 1,
                    recorded: recorded[1],
                    typed,
                },
            ];
            say_the_rest(&mut found, &overtime, left_out);
            found[1].month.overtime_unpaid_minutes
        };
        assert_eq!(said([30, 0], 0, 120), 90);
        assert_eq!(said([30, 90], 0, 120), 90);
        assert_eq!(said([0, 0], 120, 120), 0);
        assert_eq!(said([0, 150], 60, 120), 90);
    }
}
