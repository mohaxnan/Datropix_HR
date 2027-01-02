//! What kind of salary change it is, and a raise whose past is not paid (T-0280 S7, migration 0171).
//!
//! - **A raise** ([`SalaryChangeKind::Raise`]) is paid from its first day on. Dated in closed months it is paid for them by the next
//!   run ([`crate::salary_preview`]): that is what happens without a word.
//! - **A raise that was agreed from a closed month and is not paid for it** is a choice of its own with a reason of its own
//!   ([`PastNotPaid`]). It is recorded from the first day after his last closed month, and keeps the day it was agreed from. So the
//!   closed months go on reading the pay they had: nothing that is worked out for them later, a changed day, a correction or the
//!   month opened again, brings the raise back or takes it away. Only another raise dated in those months does, and its preview
//!   says so ([`crate::salary_preview::SalaryDifferenceMonth::raise_left_unpaid`]).
//! - **Who approves** reads the choice and the reason in the run that pays the raise first ([`list`]); the employment history has both.
//! - **A correction** ([`SalaryChangeKind::Correction`]) starts in his open payroll month, neither before it nor after.

use access::Caller;
use chrono::{Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Timestamp};
use people::events::FieldChange;
use people::pay_changes::{self, SalaryChangeKind};
use serde::Serialize;
use uuid::Uuid;

use crate::group_rights::{GroupRight, on_run};
use crate::runs::{RunStatus, load};
use crate::salary::{
    EmployeeSalaryChangeInput, State, is_open, last_closed, month_closed, month_of, month_text,
};
use crate::time_locks::{PersonRun, runs_paying};
use crate::{Payroll, conflict, invalid};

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

/// From the day a raise was agreed from until the day it is paid.
pub(crate) struct LeftUnpaid {
    agreed_from: NaiveDate,
    paid_from: NaiveDate,
}

impl LeftUnpaid {
    /// A day of `first..=last` lies between them.
    pub(crate) fn covers(&self, (first, last): (NaiveDate, NaiveDate)) -> bool {
        self.agreed_from <= last && first < self.paid_from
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
            paid_from: one.effective_from,
        })
        .collect())
}

/// A raise that a run pays first and that was agreed from an earlier day, without its past.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RaiseWithoutPastPay {
    pub employee: EmployeeRef,
    pub agreed_from: CivilDate,
    /// The first day it is paid.
    pub effective_from: CivilDate,
    /// The closed months since `agreed_from` that paid him without it (`YYYY-MM`).
    pub months: Vec<String>,
    /// Why they are not paid.
    pub not_paid_reason: String,
    /// Why the pay changed.
    pub reason: String,
    /// What changed, as in the employment history.
    pub changes: Vec<FieldChange>,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recorded_by: Option<EmployeeRef>,
    pub recorded_at: Timestamp,
    /// Its line in the employment history, where the paper of the decision is.
    pub history_event_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RaiseWithoutPastPayList {
    /// By employee code, then as they were recorded: of two for one day the later one is paid, and both are here.
    pub items: Vec<RaiseWithoutPastPay>,
}

/// Needs `payroll.run.read`, or a role in the run's pay group: for whoever approves the run. The raises that are paid from a day
/// of its month on and whose closed months before it are not paid. 404 unknown run.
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
    let covered = crate::pay_groups::crew(&mut tx, &run, None).await?;
    let covered: Vec<Uuid> = covered.into_iter().map(|one| one.id).collect();
    let days = (run.period_start.as_naive(), run.period_end.as_naive());
    let raises = pay_changes::raises_without_past(&mut tx, &covered, Some(days)).await?;
    let refs: Vec<Uuid> = raises
        .iter()
        .flat_map(|one| [one.employee_id, one.recorded_by_membership_id])
        .collect();
    let org = module.attendance.approvals.org.clone();
    let names = org.names(&mut tx, &refs).await?;
    let mut items = Vec::with_capacity(raises.len());
    for one in raises {
        let agreed = month_of(one.past.agreed_from.as_naive())?;
        let runs = runs_paying(&mut tx, one.employee_id, agreed, false).await?;
        let mut months: Vec<String> = runs
            .iter()
            .filter(|(_, month, status)| *month < one.effective_from && paid(status))
            .map(|(_, month, _)| month_text(*month))
            .collect();
        months.sort();
        months.dedup();
        let employee = names.get(&one.employee_id).cloned();
        items.push(RaiseWithoutPastPay {
            employee: employee.ok_or_else(AppError::internal)?,
            agreed_from: one.past.agreed_from,
            effective_from: CivilDate::from_naive(one.effective_from),
            months,
            not_paid_reason: one.past.reason,
            reason: one.reason,
            changes: one.changes,
            recorded_by: names.get(&one.recorded_by_membership_id).cloned(),
            recorded_at: Timestamp::from_datetime(one.recorded_at),
            history_event_id: one.history_event_id,
        });
    }
    tx.commit().await?;
    items.sort_by_key(|one| (one.employee.employee_code.clone(), one.recorded_at));
    Ok(RaiseWithoutPastPayList { items })
}

/// Closed, and not skipped: a skipped month paid nobody here.
fn paid(status: &str) -> bool {
    !is_open(status) && RunStatus::from_db(status) != Some(RunStatus::Skipped)
}
