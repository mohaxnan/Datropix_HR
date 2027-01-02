//! One month over all pay groups (card T-0278 S0 step 3): the payroll landing page.
//!
//! [`overview`] calculates nothing and joins what other modules own: the groups ([`crate::pay_groups`]), who is
//! employed in the month (`people::payroll`) and in which group ([`crate::pay_groups::groups_of_people`]), the runs as
//! the run list shows them ([`crate::runs`]) with whom a calculation left out, the step
//! ([`crate::month::steps_of`]) and the earlier open month a new run is refused with
//! ([`crate::month_order::oldest_unclosed`]). Every read is one statement for all groups: the number of queries does
//! not grow with the groups or their people.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use attendance::sheet::{SheetKey, SheetOf};
use chrono::{DateTime, Utc};
use kernel::{AppError, CivilDate, Timestamp};
use serde::Serialize;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::attendance_month::company_source;
use crate::group_rights::{GroupRight, groups_with};
use crate::month::{
    PayrollMonthStep, PayrollMonthStepCode, PayrollMonthStepState, Turn, WhoCan, say_who, steps_of,
    waiting_requests,
};
use crate::month_order::{PayrollUnclosedMonth, oldest_unclosed};
use crate::pay_group_members::{NextMonths, knows_leavers};
use crate::pay_group_settings::pay_date;
use crate::runs::{PayrollRun, RunStatus, runs_in_month};
use crate::{Payroll, invalid};

/// A payroll month of one pay group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollMonthGroup {
    pub pay_group_id: Uuid,
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub is_default: bool,
    /// The people employed in the month whom the group pays in it, as they stand now: whom a calculation would make a
    /// payslip for. Known without a run. `run.employee_count` is the number of the last calculation; the two differ
    /// when somebody joined or left since. Null for a month after the one the group runs next, for a reader with neither
    /// payroll.run.manage nor people.employee.read: the number would tell that somebody leaves (q1048-3).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub people_count: Option<i64>,
    /// The run of the month as the run list shows it; null when there is none. `is_trial` tells a trial run from a live
    /// one: a group has at most one run a month, live or trial.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run: Option<PayrollRun>,
    /// How many people the last calculation does not pay (`total` of the run's exclusions). Null when nothing was
    /// calculated (no run, DRAFT, SKIPPED): only a calculation knows it. While `run.needs_recalculation` is true it is
    /// the number of the calculation that is out of date.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left_out: Option<i64>,
    /// The step to do now, by the rule of `next_step` in the month state, judged for the people and the run of this
    /// group. As there, it can be ATTENDANCE or REQUESTS although the server lets the run go on without them. Null when nothing is left to do: the run
    /// is LOCKED or SKIPPED, or it is a calculated trial run, which is never sent.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_step: Option<PayrollMonthStepCode>,
    /// The oldest earlier month of the group that is neither LOCKED nor SKIPPED: the month a new run is refused with
    /// (409 `month` PREVIOUS_UNCLOSED). Null when there is none; trial runs do not count. A new run can be refused for
    /// another reason too (EARLIER_THAN_LATEST, MEMBER_MONTH_UNRUN).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub blocked_by: Option<PayrollUnclosedMonth>,
    /// The pay day of the group in this month, that of the run when there is one (T-0280); null = not stated. Always
    /// sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_date: Option<CivilDate>,
    /// The run of the month pays people without attendance because their sheet is not confirmed, and the sheet of the group still is not
    /// (T-0288): what it says about them becomes differences once somebody confirms it. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_unconfirmed: bool,
    /// The six steps of the month state for this group: its people, its run and where it takes attendance from (T-0280). The payroll
    /// managers of the group are among those a step waits for, as far as their role goes. ATTENDANCE is DONE once the sheet its
    /// people stand on is confirmed: its own (T-0288), else that of the legal entity. Empty for a skipped month and for a calculated trial run; a trial run has no SEND, APPROVE and
    /// LOCK. Always sent.
    #[serde(default)]
    pub steps: Vec<PayrollMonthStep>,
    /// `YYYY-MM`, oldest first: every month up to this one for which somebody is placed in the group and which it never ran (T-0280).
    /// A skipped month counts as run, a trial run does not. Empty for a group without placed people. Always sent.
    #[serde(default)]
    pub unrun_months: Vec<String>,
    /// How many salaries the last calculation found in order (T-0280). Null without a calculation (no run, DRAFT, SKIPPED) and once
    /// the run is LOCKED. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub health: Option<PayrollMonthHealth>,
}

/// The salaries of a calculated run that are in order, as the check of the month judges them (`stopped_count` there): from the stored
/// payslips, with the bank account and identity number on file now. What changed since the calculation is known only to the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollMonthHealth {
    /// People with a payslip.
    pub people_count: i64,
    /// Of these: people with something that stops their salary or the sending of the run.
    pub stopped_count: i64,
    pub calculated_at: Timestamp,
}

/// Every active pay group in one month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollMonthOverview {
    /// `YYYY-MM`.
    pub month: String,
    /// The last day of the month is over.
    pub month_over: bool,
    /// By legal entity, the default group first, then by Arabic name. A group that is turned off is not here; its
    /// runs are in the run list.
    pub items: Vec<PayrollMonthGroup>,
}

/// Needs `payroll.run.read` for the whole company, as the run list; a payroll manager of a group sees his groups. 400 `month` INVALID_FORMAT. An unknown legal entity
/// has no groups, as it has no runs in the list. Calculates nothing.
pub async fn overview(
    module: &Payroll,
    caller: &Caller<'_>,
    legal_entity_id: Option<Uuid>,
    month: &str,
) -> Result<PayrollMonthOverview, AppError> {
    let (from, to) =
        attendance::report::parse_month(month).ok_or_else(|| invalid("month", "INVALID_FORMAT"))?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let seen = groups_with(&mut tx, caller, GroupRight::View).await?;
    let groups = crate::pay_groups::all(&mut tx, legal_entity_id).await?;
    let defaults: HashMap<Uuid, Uuid> = groups
        .iter()
        .filter(|group| group.is_default)
        .map(|group| (group.legal_entity_id, group.id))
        .collect();

    let people = people::payroll::employed_in_period(&mut tx, legal_entity_id, from, to).await?;
    let group_of = crate::pay_groups::groups_of_people(&mut tx, from, &people, &defaults).await?;
    let people_count = tally(group_of.values().copied());
    let employees: Vec<Uuid> = people.iter().map(|(employee, _)| *employee).collect();
    let requests = waiting_requests(module, &mut tx, &employees, from, to).await?;
    let waiting = tally(
        requests
            .iter()
            .filter_map(|request| group_of.get(&request.employee_id).copied()),
    );

    let mut sheets: BTreeSet<SheetKey> = defaults
        .keys()
        .map(|entity| SheetKey::of_entity(*entity, from))
        .collect();
    // The pay groups that count other days have a sheet of their own (T-0288).
    let places = crate::sheet_places::of_month(&mut tx, from).await?;
    let own: HashMap<Uuid, SheetKey> = places
        .groups
        .iter()
        .map(|group| {
            let of = group.of();
            (group.group, SheetKey { of, month: from })
        })
        .collect();
    sheets.extend(own.values().copied());
    let versions = attendance::sheet::versions_in_force(&mut tx, &sheets).await?;
    let in_force: Vec<Uuid> = versions.values().copied().collect();
    let confirmations = attendance::sheet::confirmations(&mut tx, &in_force).await?;
    let company = company_source(&mut tx).await?;

    let mut runs: HashMap<Uuid, (PayrollRun, i64)> = runs_in_month(&mut tx, legal_entity_id, from)
        .await?
        .into_iter()
        .map(|(run, left_out)| (run.pay_group_id, (run, left_out)))
        .collect();
    let group_ids: Vec<Uuid> = groups.iter().map(|group| group.id).collect();
    let mut blocked = oldest_unclosed(&mut tx, &group_ids, from).await?;
    // Who may not know of leavers is told no number after the month the group runs next.
    let told_to = if knows_leavers(&mut tx, caller).await? {
        None
    } else {
        Some(NextMonths::of(&mut tx, &group_ids, module.today()).await?)
    };
    let mut unrun = crate::pay_groups::all_unrun_months(&mut tx, &group_ids, from).await?;
    let shown: Vec<&PayrollRun> = runs.values().map(|(run, _)| run).collect();
    let mut health = crate::month_health::of_runs(&mut tx, &shown).await?;
    let all_sheets: Vec<SheetOf> = sheets.iter().map(|sheet| sheet.of).collect();
    let mut who = WhoCan::of(module, &mut tx, &all_sheets).await?;
    who.set_requests(&requests, |employee| group_of.get(&employee).copied());

    let mut items: Vec<PayrollMonthGroup> = groups
        .into_iter()
        .filter(|group| group.active)
        .filter(|group| seen.as_ref().is_none_or(|seen| seen.contains(&group.id)))
        .map(|group| {
            let (run, left_out) = runs.remove(&group.id).unzip();
            let confirmed = versions
                .get(
                    own.get(&group.id)
                        .unwrap_or(&SheetKey::of_entity(group.legal_entity_id, from)),
                )
                .and_then(|version| confirmations.get(version))
                .map(|version| version.confirmed_at);
            // The run keeps the source it was opened with; the next one takes that of the group.
            let chosen = match &run {
                Some(run) => run.attendance_source,
                None => group.attendance_source,
            };
            let from_sheet = chosen.unwrap_or(company) == SheetAttendanceSource::ConfirmedSheet;
            let without = run
                .as_ref()
                .is_some_and(|run| run.unconfirmed_accepted.is_some());
            let sheet_required = from_sheet && !without;
            let requests_waiting = waiting.get(&group.id).copied().unwrap_or(0);
            let steps = own_steps(run.as_ref(), sheet_required, confirmed, requests_waiting);
            PayrollMonthGroup {
                unrun_months: unrun.remove(&group.id).unwrap_or_default(),
                health: run.as_ref().and_then(|run| health.remove(&run.id)),
                pay_group_id: group.id,
                legal_entity_id: group.legal_entity_id,
                name_ar: group.name_ar,
                name_en: group.name_en,
                is_default: group.is_default,
                people_count: told_to
                    .as_ref()
                    .is_none_or(|next| from <= next.month(group.id))
                    .then(|| people_count.get(&group.id).copied().unwrap_or(0)),
                left_out: run
                    .as_ref()
                    .filter(|run| is_calculated(run.status))
                    .and(left_out),
                next_step: steps
                    .iter()
                    .find(|step| step.state == PayrollMonthStepState::Now)
                    .map(|step| step.step),
                steps,
                blocked_by: blocked.remove(&group.id),
                pay_date: match &run {
                    Some(run) => run.pay_date,
                    None => group
                        .pay_day
                        .and_then(|day| pay_date(from, day))
                        .map(CivilDate::from_naive),
                },
                attendance_unconfirmed: from_sheet && without && confirmed.is_none(),
                run,
            }
        })
        .collect();
    let turns = items.iter_mut().map(|item| Turn {
        steps: &mut item.steps,
        sheet: own
            .get(&item.pay_group_id)
            .map_or(SheetOf::from(item.legal_entity_id), |sheet| sheet.of),
        pay_group_id: item.pay_group_id,
        run: item.run.as_ref(),
    });
    say_who(module, &mut tx, caller, &who, turns).await?;
    // A default group may have been made just now.
    tx.commit().await?;
    Ok(PayrollMonthOverview {
        month: month.to_owned(),
        month_over: module.today() > to,
        items,
    })
}

fn tally(groups: impl Iterator<Item = Uuid>) -> HashMap<Uuid, i64> {
    let mut counts: HashMap<Uuid, i64> = HashMap::new();
    for group in groups {
        *counts.entry(group).or_default() += 1;
    }
    counts
}

/// The run has payslips, and so the rows of whom it does not pay.
const fn is_calculated(status: RunStatus) -> bool {
    !matches!(status, RunStatus::Draft | RunStatus::Skipped)
}

/// The steps of [`steps_of`], as the month state has them; none for a skipped month and for a trial run that is calculated:
/// neither is ever sent.
fn own_steps(
    run: Option<&PayrollRun>,
    sheet_required: bool,
    confirmed: Option<DateTime<Utc>>,
    requests_waiting: i64,
) -> Vec<PayrollMonthStep> {
    let is_over = |run: &PayrollRun| {
        run.status == RunStatus::Skipped
            || (run.is_trial && is_calculated(run.status) && !run.needs_recalculation)
    };
    if run.is_some_and(is_over) {
        return Vec::new();
    }
    let mut steps = steps_of(run, sheet_required, confirmed, requests_waiting);
    if run.is_some_and(|run| run.is_trial) {
        use PayrollMonthStepCode::{Approve, Lock, Send};
        steps.retain(|step| !matches!(step.step, Send | Approve | Lock));
    }
    steps
}
