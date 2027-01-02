//! What kind of salary change it is, and a raise whose past is not paid (T-0280 S7, migration 0171).
//!
//! - **A raise** ([`SalaryChangeKind::Raise`]) is paid from its first day on. Dated in closed months it is paid for them by the next
//!   run ([`crate::salary_preview`]): that is what happens without a word.
//! - **A raise that was agreed from a closed month and is not paid for it** is a choice of its own with a reason of its own
//!   ([`PastNotPaid`]). It is recorded from the first day after his last closed month, and keeps the day it was agreed from. So the
//!   closed months go on reading the pay they had: nothing that is worked out for them later, a changed day, a correction or the
//!   month opened again, brings the raise back or takes it away. Only another raise dated in those months does, and its preview
//!   says so ([`crate::salary_preview::SalaryDifferenceMonth::raise_left_unpaid`]).
//! - **Who approves** reads the choice and the reason in the run that pays the raise first ([`list`]), and what became of each month between;
//!   the employment history has both. Its approval request has only their number (`raises_without_past_count`). A skipped run pays nobody, so the next one says it.
//! - **Whoever made that choice** does not approve that run in somebody's place, the account owner excepted ([`crate::stand_in`]).
//! - **A correction** ([`SalaryChangeKind::Correction`]) starts in his open payroll month, neither before it nor after.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use access::Caller;
use chrono::{DateTime, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
use people::events::FieldChange;
use people::pay_changes::{self, RaiseWithoutPast, RecordedAfter, SalaryChangeKind};
use serde::Serialize;
use uuid::Uuid;

use crate::group_rights::{GroupRight, holds, on_run};
use crate::payslips::PayComponentName;
use crate::runs::{PayrollRun, RunStatus, load};
use crate::salary::{
    EmployeeSalaryChangeInput, State, is_open, last_closed, month_closed, month_of, month_text,
};
use crate::time_locks::{PersonRun, runs_paying};
use crate::{Payroll, conflict, invalid, query_failed};

/// 409 detail code (field `effective_from`): a correction after his open payroll month.
pub const CORRECTION_SCHEDULED: &str = "CORRECTION_SCHEDULED";
/// 409 detail code (field `effective_from`): a raise whose past is not paid starts on the first day after his last closed month.
pub const NOT_FIRST_OPEN_DAY: &str = "NOT_FIRST_OPEN_DAY";
/// 409 detail code (field `past_not_paid`): no month between the two days is closed, so the raise is simply dated earlier.
pub const NO_CLOSED_MONTH: &str = "NO_CLOSED_MONTH";
/// Characters of the reason (migration 0171 CHECK).
const REASON: std::ops::RangeInclusive<usize> = 10..=300;

/// Checks `kind` and `past_not_paid` of a change. `runs`: those that pay him from the month of `effective_from` on. 400
/// `past_not_paid` NOT_ALLOWED (not a RAISE), `past_not_paid.reason` LENGTH, `past_not_paid.agreed_from` NOT_BEFORE, `check` NOT_ALLOWED;
/// 409 `past_not_paid.agreed_from` BEFORE_CONTRACT_START, `past_not_paid` [`NO_CLOSED_MONTH`], and `effective_from`
/// [`NOT_FIRST_OPEN_DAY`], [`CORRECTION_SCHEDULED`] and MONTH_CLOSED.
pub(crate) async fn check(
    tx: &mut TenantTx,
    state: &State,
    input: &EmployeeSalaryChangeInput,
    runs: &[PersonRun],
    today: NaiveDate,
) -> Result<(), AppError> {
    let from = input.effective_from.as_naive();
    if input.kind == Some(SalaryChangeKind::Correction) {
        if let Some(run) = last_closed(runs) {
            return Err(month_closed(run));
        }
        // This month, or the one after it when this one is closed.
        let now = month_of(today)?;
        let of_now = runs_paying(tx, state.employee_id, now, false).await?;
        let open = match last_closed(&of_now) {
            Some((_, month, _)) => next(*month)?,
            None => now,
        };
        if month_of(from)? > open {
            return Err(conflict(
                "A correction starts in the payroll month that is open. Record a raise for a later day.",
                "effective_from",
                CORRECTION_SCHEDULED,
            ));
        }
    }
    let Some(past) = &input.past_not_paid else {
        return Ok(());
    };
    if input.kind != Some(SalaryChangeKind::Raise) {
        return Err(invalid("past_not_paid", "NOT_ALLOWED"));
    }
    if input.check.is_some() {
        return Err(invalid("check", "NOT_ALLOWED"));
    }
    if !REASON.contains(&past.reason.trim().chars().count()) {
        return Err(invalid("past_not_paid.reason", "LENGTH"));
    }
    let agreed = past.agreed_from.as_naive();
    if agreed >= from {
        return Err(invalid("past_not_paid.agreed_from", "NOT_BEFORE"));
    }
    if agreed < state.contract.start_date {
        return Err(conflict(
            "The raise was agreed from a day before the contract that pays it starts.",
            "past_not_paid.agreed_from",
            pay_changes::BEFORE_CONTRACT_START,
        ));
    }
    let since = runs_paying(tx, state.employee_id, month_of(agreed)?, false).await?;
    let Some((_, closed, _)) = last_closed(&since) else {
        return Err(conflict(
            "No payroll month since that day is closed: date the raise on it.",
            "past_not_paid",
            NO_CLOSED_MONTH,
        ));
    };
    if from != next(*closed)? {
        return Err(conflict(
            "A raise whose past is not paid starts on the first day after the last closed payroll month.",
            "effective_from",
            NOT_FIRST_OPEN_DAY,
        ));
    }
    Ok(())
}

fn next(month: NaiveDate) -> Result<NaiveDate, AppError> {
    month
        .checked_add_months(Months::new(1))
        .ok_or_else(AppError::internal)
}

/// From the day a raise was agreed from until the day it is paid, or until the first day a change recorded after it pays: from
/// there on the pay before another raise is the pay of that change, not the one without this raise.
pub(crate) struct LeftUnpaid {
    agreed_from: NaiveDate,
    paid_from: NaiveDate,
}

impl LeftUnpaid {
    /// A day of `first..=last` lies between them.
    pub(crate) fn covers(&self, (first, last): (NaiveDate, NaiveDate)) -> bool {
        let day = self.agreed_from.max(first);
        day <= last && day < self.paid_from
    }
}

pub(crate) async fn left_unpaid(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<LeftUnpaid>, AppError> {
    let raises = pay_changes::raises_without_past(tx, &[employee_id], None).await?;
    Ok(raises
        .into_iter()
        .map(|one| LeftUnpaid {
            agreed_from: one.past.agreed_from.as_naive(),
            paid_from: one
                .later
                .iter()
                .map(|change| change.effective_from)
                .fold(one.effective_from, NaiveDate::min),
        })
        .collect())
}

/// What a month between the two days of such a raise pays him.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RaiseMonthState {
    /// It is closed and paid him without the raise.
    NotPaid,
    /// Its run is open, for example after it was opened again, and pays him without the raise.
    Open,
    /// It was skipped: nobody was paid with it here.
    Skipped,
    /// A change that was recorded later is dated in it and pays him the amount of this raise, or more, for all its days from
    /// `agreed_from` on: by the month's own run or as a difference.
    PaidByLaterChange,
    /// The same, with a lower amount, or not for all those days: the rest stays unpaid.
    PartlyPaid,
}

/// One month between the two days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RaiseWithoutPastMonth {
    /// `YYYY-MM`.
    pub month: String,
    pub state: RaiseMonthState,
    /// What this raise makes of the amounts it changed (`changes`), a whole month. Only with PAID_BY_LATER_CHANGE and PARTLY_PAID.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub agreed_amount: Option<Money>,
    /// The same amounts as he is paid them in that month, a whole month; the lowest when they moved inside it. As `agreed_amount`.
    /// Read from salary changes only: a correction of that month by hand is not in it (q1119-2), and an allowance the later change does
    /// not name counts as it was just before this raise (q1119-3).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_amount: Option<Money>,
}

/// A raise that a run pays first and that was agreed from an earlier day, without its past.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RaiseWithoutPastPay {
    pub employee: EmployeeRef,
    pub agreed_from: CivilDate,
    /// The first day it is paid.
    pub effective_from: CivilDate,
    /// The months from `agreed_from` until `effective_from` that have a payroll run of his, oldest first, as they are now. A month
    /// without one, as those before the company's first run here, is not named: only `agreed_from` tells of it.
    pub months: Vec<RaiseWithoutPastMonth>,
    /// Why they are not paid.
    pub not_paid_reason: String,
    /// Why the pay changed. Null without `people.employee.read`, and to the employee himself.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// What changed, as in the employment history.
    pub changes: Vec<FieldChange>,
    /// The names of the allowances in `changes` (fields `allowance:<code>`), one per code, as his own records say them last.
    pub allowance_names: Vec<PayComponentName>,
    /// Null for a user without an employee record, and to the employee himself.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recorded_by: Option<EmployeeRef>,
    pub recorded_at: Timestamp,
    /// Its line in the employment history, where the paper of the decision is. As `reason`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub history_event_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RaiseWithoutPastPayList {
    /// By employee code, then as they were recorded: of two for one day the later one is paid, and both are here.
    pub items: Vec<RaiseWithoutPastPay>,
}

/// Needs `payroll.run.read`, or a role in the run's pay group: for whoever approves the run. The raises without their past that this
/// run pays first ([`first_paid_by`]), with every month between. 404 unknown run.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RaiseWithoutPastPayList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id).await?;
    let run = run.ok_or_else(AppError::not_found)?;
    let raises = first_paid_by(&mut tx, &run).await?;
    let refs: Vec<Uuid> = raises
        .iter()
        .flat_map(|one| [one.employee_id, one.recorded_by_membership_id])
        .collect();
    let org = module.attendance.approvals.org.clone();
    let names = org.names(&mut tx, &refs).await?;
    // The same two rules as on the payslip ([`crate::payslips::get`]).
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    let reads_history = holds(&mut tx, caller, people::EMPLOYEE_READ).await?;
    let mut items = Vec::with_capacity(raises.len());
    for one in raises {
        let himself = own == Some(one.employee_id);
        let months = months_between(&mut tx, &one).await?;
        let allowance_names = allowance_names(&mut tx, &one).await?;
        let employee = names.get(&one.employee_id).cloned();
        let recorded_by = names.get(&one.recorded_by_membership_id).cloned();
        let history = (reads_history && !himself).then_some((one.reason, one.history_event_id));
        let (reason, history_event_id) = history.unzip();
        items.push(RaiseWithoutPastPay {
            employee: employee.ok_or_else(AppError::internal)?,
            agreed_from: one.past.agreed_from,
            effective_from: CivilDate::from_naive(one.effective_from),
            months,
            not_paid_reason: one.past.reason,
            reason,
            changes: one.changes,
            allowance_names,
            recorded_by: recorded_by.filter(|_| !himself),
            recorded_at: Timestamp::from_datetime(one.recorded_at),
            history_event_id,
        });
    }
    tx.commit().await?;
    items.sort_by_key(|one| (one.employee.employee_code.clone(), one.recorded_at));
    Ok(RaiseWithoutPastPayList { items })
}

/// An allowance of the raise can be in no payslip of the run, so its name comes with it.
async fn allowance_names(
    tx: &mut TenantTx,
    raise: &RaiseWithoutPast,
) -> Result<Vec<PayComponentName>, AppError> {
    let fields: Vec<&str> = raise.amounts().map(|(field, ..)| field).collect();
    let mut names = crate::payslip_pdf::component_names(tx, raise.employee_id).await?;
    names.retain(|(code, ..)| fields.contains(&pay_changes::allowance_field(code).as_str()));
    Ok(names
        .into_iter()
        .map(|(code, name_ar, name_en)| PayComponentName {
            code,
            name_ar,
            name_en,
        })
        .collect())
}

/// How many raises that `run` pays first leave an earlier month unpaid, whole or in part: what its approval request says of [`list`].
/// A month that is open again counts as well (q1140-1): it pays him without the raise, and can be closed like that.
pub(crate) async fn left_unpaid_count(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<usize, AppError> {
    let mut count = 0;
    for raise in first_paid_by(tx, run).await? {
        let months = months_between(tx, &raise).await?;
        let unpaid = |month: &RaiseWithoutPastMonth| {
            matches!(
                month.state,
                RaiseMonthState::NotPaid | RaiseMonthState::Open | RaiseMonthState::PartlyPaid
            )
        };
        count += usize::from(months.iter().any(unpaid));
    }
    Ok(count)
}

/// Who chose, for a raise that `run_id` pays first, not to pay its past.
pub(crate) async fn choosers_of_run(
    tx: &mut TenantTx,
    run_id: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    let Some(run) = load(tx, run_id).await? else {
        return Ok(Vec::new());
    };
    let raises = first_paid_by(tx, &run).await?;
    Ok(raises
        .into_iter()
        .map(|one| one.recorded_by_membership_id)
        .collect())
}

/// The raises without their past that `run` is the first to pay: of its people, paid from a day of its month or before, and no earlier
/// run of theirs since that day that was not skipped. None for a skipped run: it pays nobody.
async fn first_paid_by(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<Vec<RaiseWithoutPast>, AppError> {
    if run.status == RunStatus::Skipped {
        return Ok(Vec::new());
    }
    let month = run.period_start.as_naive();
    let crew = crate::pay_groups::crew(tx, run, None).await?;
    let crew: Vec<Uuid> = crew.into_iter().map(|one| one.id).collect();
    let until = Some(run.period_end.as_naive());
    let mut raises = pay_changes::raises_without_past(tx, &crew, until).await?;
    let paid = paid_before(tx, &raises, month).await?;
    raises.retain(|one| !paid.contains(&one.id));
    let mut first = Vec::with_capacity(raises.len());
    for one in raises {
        // A run that was opened and not calculated yet pays it as well.
        let since = month_of(one.effective_from)?;
        let runs = runs_paying(tx, one.employee_id, since, false).await?;
        if !runs.iter().any(|(_, of, s)| *of < month && !skipped(s)) {
            first.push(one);
        }
    }
    Ok(first)
}

/// Those of `raises` that a payslip of a month before `month` paid already: the most of them, so they are left out in one read.
async fn paid_before(
    tx: &mut TenantTx,
    raises: &[RaiseWithoutPast],
    month: NaiveDate,
) -> Result<Vec<Uuid>, AppError> {
    let ids: Vec<Uuid> = raises.iter().map(|one| one.id).collect();
    let employees: Vec<Uuid> = raises.iter().map(|one| one.employee_id).collect();
    let since: Vec<NaiveDate> = raises
        .iter()
        .map(|one| month_of(one.effective_from))
        .collect::<Result<_, _>>()?;
    sqlx::query_scalar(
        "SELECT x.id FROM unnest($2::uuid[], $3::uuid[], $4::date[]) AS x(id, employee_id, since) \
         WHERE EXISTS (SELECT 1 FROM payroll_payslips p \
           JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
           WHERE p.tenant_id = $1 AND p.employee_id = x.employee_id AND NOT r.is_trial AND r.status <> 'SKIPPED' \
             AND r.period_start >= x.since AND r.period_start < $5)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .bind(employees)
    .bind(since)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which raises were paid before"))
}

/// A run of a month between: (id, first and last day, status, when it was calculated, the changes whose difference for it stands).
type MonthRun = (
    Uuid,
    NaiveDate,
    NaiveDate,
    String,
    Option<DateTime<Utc>>,
    Vec<Uuid>,
);

/// The months of `raise` from the day it was agreed from until the day it is paid, and what each pays.
async fn months_between(
    tx: &mut TenantTx,
    raise: &RaiseWithoutPast,
) -> Result<Vec<RaiseWithoutPastMonth>, AppError> {
    let agreed = month_of(raise.past.agreed_from.as_naive())?;
    let runs = runs_paying(tx, raise.employee_id, agreed, false).await?;
    let ids: Vec<Uuid> = runs
        .into_iter()
        .filter(|(_, month, _)| *month < raise.effective_from)
        .map(|(id, ..)| id)
        .collect();
    let runs: Vec<MonthRun> = sqlx::query_as(
        "SELECT r.id, r.period_start, r.period_end, r.status, r.calculated_at, ARRAY( \
           SELECT c.contract_pay_change_id FROM payroll_payslip_corrections c \
           WHERE c.tenant_id = r.tenant_id AND c.run_id = r.id AND c.employee_id = $3 \
             AND (c.cancelled_at IS NULL OR c.cancel_reason = 'FINAL_SETTLEMENT') \
             AND c.contract_pay_change_id IS NOT NULL AND (c.net_difference > 0 OR c.outside_run_now IS NOT NULL)) \
         FROM payroll_runs r WHERE r.tenant_id = $1 AND r.id = ANY($2) ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .bind(raise.employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the months a raise is not paid for"))?;
    let mut months: BTreeMap<NaiveDate, RaiseWithoutPastMonth> = BTreeMap::new();
    for (_, first, last, status, calculated_at, differences) in runs {
        let open = is_open(&status);
        // A month that was open when the later change was recorded pays it itself; a closed one owes it as a difference, and that can
        // be taken back.
        let counts = |change: &&RecordedAfter| {
            change.effective_from <= last
                && (open
                    || calculated_at.is_some_and(|at| at > change.recorded_at)
                    || change.entry_ids.iter().any(|id| differences.contains(id)))
        };
        let later: Vec<&RecordedAfter> = raise.later.iter().filter(counts).collect();
        let due = (raise.past.agreed_from.as_naive().max(first), last);
        let mut amounts = None;
        let state = if skipped(&status) {
            RaiseMonthState::Skipped
        } else if !later.is_empty() {
            let (agreed, paid) = agreed_and_paid(raise, &later, due);
            amounts = Some((Money::from_halalas(agreed), Money::from_halalas(paid)));
            if paid < agreed {
                RaiseMonthState::PartlyPaid
            } else {
                RaiseMonthState::PaidByLaterChange
            }
        } else if open {
            RaiseMonthState::Open
        } else {
            RaiseMonthState::NotPaid
        };
        let (agreed_amount, paid_amount) = amounts.unzip();
        let shown = RaiseWithoutPastMonth {
            month: month_text(first),
            state,
            agreed_amount,
            paid_amount,
        };
        // Two runs of one month, one of them skipped: the other one pays him.
        match months.entry(first) {
            Entry::Vacant(empty) => {
                empty.insert(shown);
            }
            Entry::Occupied(mut of_month) => {
                if of_month.get().state == RaiseMonthState::Skipped {
                    of_month.insert(shown);
                }
            }
        }
    }
    Ok(months.into_values().collect())
}

/// What `raise` makes of the amounts it changed, and the lowest he is paid of them on a day of `first..=last` by `later`, the changes
/// that month pays, in the order they were recorded.
fn agreed_and_paid(
    raise: &RaiseWithoutPast,
    later: &[&RecordedAfter],
    (first, last): (NaiveDate, NaiveDate),
) -> (i64, i64) {
    let agreed = raise.amounts().map(|(_, _, now)| now).sum();
    // As the pay itself is read: of two days the later one, of two entries for one day the one recorded last.
    let mut later = later.to_vec();
    later.sort_by_key(|change| change.effective_from);
    let on = |day: NaiveDate| -> i64 {
        let until = later.iter().filter(|change| change.effective_from <= day);
        let of = |(field, before, _): (&str, i64, i64)| {
            let said = until.clone().rev().find_map(|one| one.amount_of(field));
            said.unwrap_or(before)
        };
        raise.amounts().map(of).sum()
    };
    let inside = later.iter().map(|change| change.effective_from);
    let inside = inside.filter(|day| (first..=last).contains(day));
    let paid = inside.map(on).fold(on(first), i64::min);
    (agreed, paid)
}

/// A skipped month pays nobody here.
fn skipped(status: &str) -> bool {
    RunStatus::from_db(status) == Some(RunStatus::Skipped)
}
