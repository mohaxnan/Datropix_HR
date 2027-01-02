//! Attendance differences that no locked salary has paid or taken (card T-0231). A day that changed after its
//! month was paid waits for a later salary; when that month has no run, nobody would hear of it. This module
//! names every one of them: who, which day, how much, for which month, and what it waits for.
//!
//! It only reads. Money moves in [`crate::attendance_difference`] alone, so this list never decides what a run
//! pays: it asks which payslips hold a difference and prices the day with the same arithmetic.
//!
//! - A difference is settled when a payslip of a LOCKED run holds it, or HR ignored it or settled it outside.
//! - One whose salary month has no run stays where it is: creating that run is a decision of a person.
//! - One whose salary month was locked without it goes into the next run that is calculated. The month check of
//!   that run still names it, so it never comes as a surprise.

use std::collections::{HashMap, HashSet};

use access::Caller;
use attendance::compute::local_date;
use attendance::sheet::OpenDay;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::corrections::{self, PayslipCorrectionWaitsFor};
use crate::payslips::CarryReason;
use crate::runs::RunStatus;
use crate::{Payroll, RUN_READ, attendance_difference, invalid, query_failed};

/// What a difference waits for, and so what to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OpenDifferenceState {
    /// HR has not decided it: decide it on the attendance sheet.
    Undecided,
    /// The salary month has no run, so nothing pays or takes it. It waits until somebody creates that run.
    NoRun,
    /// The run of the salary month is open and does not have it yet: calculate it again.
    NotInRun,
    /// The run of the salary month was sent, locked or skipped without it. Once that run is locked (or skipped,
    /// T-0244 S5), the next run that is calculated takes it.
    Passed,
    /// It is against the employee and the run of `run_month` did not take it, because the date of his written
    /// consent is not recorded. Record it in that run; when that run is closed, in the next one.
    ConsentMissing,
    /// It is against the employee and did not fit into what may be deducted in `run_month` (half of the wage). It is
    /// never split: the next run tries again.
    OverLimit,
    /// He left before the salary that would take it. No run covers him: his final settlement takes it. Also one that his settlement was
    /// sent with.
    FinalSettlement,
    /// The same, but his final settlement is confirmed without it, so nothing takes it by itself: pay or take it by hand, then mark it as
    /// settled outside on the attendance sheet. One the company does not take back is left as it is.
    AfterSettlement,
    /// A calculated run has it. It is settled when that run is locked.
    InRun,
    /// The month of the day was not paid from its attendance sheet, so no run can price it: settle it by hand.
    NotPriced,
}

/// A changed day that no locked salary has paid or taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OpenAttendanceDifference {
    /// `/v1/time/sheet-differences/{id}`.
    pub difference_id: Uuid,
    pub legal_entity_id: Uuid,
    pub employee: EmployeeRef,
    pub work_date: CivilDate,
    /// The month of the day (`YYYY-MM`).
    pub month: String,
    pub state: OpenDifferenceState,
    /// What it is worth now; below zero = to be taken from the employee. Null while the month of the day has no
    /// payslip from its attendance sheet, and always with NOT_PRICED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// The part for overtime when the month of the day paid it by hand (T-0280): not in `amount`; in the `by_hand_` sums; below zero = he got
    /// more by hand than is right now. Not sent when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_hand: Option<Money>,
    /// Overtime of the day that nobody accepted or refused; it is not in `amount`.
    pub overtime_waiting_minutes: i64,
    /// The month whose salary HR added it to (`YYYY-MM`); null with UNDECIDED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub salary_month: Option<String>,
    /// IN_RUN: the month of the run that has it (`YYYY-MM`). CONSENT_MISSING, OVER_LIMIT: of the latest run that did not
    /// take it. NOT_IN_RUN, PASSED: as `salary_month`. Else null.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_month: Option<String>,
    /// The run of `run_month`; null when nobody created it yet (only in the month check).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_id: Option<Uuid>,
    /// His last working day, when one is recorded.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left_on: Option<CivilDate>,
    /// When the change became known.
    pub since: Timestamp,
    /// Whole days from `since` to today in Saudi Arabia.
    pub days_waiting: i64,
}

/// How many differences, and their amounts on both sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OpenDifferenceSum {
    pub count: i64,
    /// In favour of employees, 0 or above.
    pub to_pay: Money,
    /// Against employees, 0 or below.
    pub to_take: Money,
    /// Differences without an amount: they are in no sum.
    pub without_amount: i64,
    /// Overtime in favour of employees that the month of the day paid by hand, above 0: HR hands it over, no run pays it. Not in `to_pay`. Not
    /// sent when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_hand_to_pay: Option<Money>,
    /// The same where he got more by hand than is right now, below 0. Not in `to_take`. Not sent when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_hand_to_take: Option<Money>,
    /// Overtime of these days that nobody accepted or refused yet, in minutes: it is in no amount. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub overtime_waiting_minutes: i64,
}

impl OpenDifferenceSum {
    pub(crate) fn of(items: &[OpenAttendanceDifference]) -> Self {
        Self::of_amounts(items.iter().map(|item| {
            let by_hand = item.by_hand.map_or(0, |by_hand| by_hand.halalas());
            let worth = item.amount.map(|amount| (amount.halalas(), by_hand));
            (worth, item.overtime_waiting_minutes)
        }))
    }

    /// Of each difference the amount and the part that is settled by hand, as [`attendance_difference::worth`] gives them, and its overtime
    /// that waits.
    fn of_amounts(amounts: impl IntoIterator<Item = (Option<(i64, i64)>, i64)>) -> Self {
        let (mut count, mut to_pay, mut to_take, mut without_amount) = (0, 0, 0, 0);
        let (mut hand_over, mut too_much, mut waiting) = (0, 0, 0);
        for (worth, overtime_waiting) in amounts {
            count += 1;
            waiting += overtime_waiting;
            let Some((amount, by_hand)) = worth else {
                without_amount += 1;
                continue;
            };
            to_pay += amount.max(0);
            to_take += amount.min(0);
            hand_over += by_hand.max(0);
            too_much += by_hand.min(0);
        }
        let stated = |sum: i64| (sum != 0).then_some(Money::from_halalas(sum));
        OpenDifferenceSum {
            count,
            to_pay: Money::from_halalas(to_pay),
            to_take: Money::from_halalas(to_take),
            without_amount,
            by_hand_to_pay: stated(hand_over),
            by_hand_to_take: stated(too_much),
            overtime_waiting_minutes: waiting,
        }
    }
}

/// A page of open differences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OpenAttendanceDifferencePage {
    /// Of everything that matches the filter, on every page.
    pub sum: OpenDifferenceSum,
    /// The oldest day first.
    pub items: Vec<OpenAttendanceDifference>,
    pub page: PageInfo,
}

/// Which differences to list.
#[derive(Debug, Clone, Default)]
pub struct OpenDifferenceFilter {
    pub legal_entity_id: Option<Uuid>,
    /// `YYYY-MM`, the month of the day.
    pub month: Option<String>,
    /// `YYYY-MM`, the month HR added it to.
    pub salary_month: Option<String>,
    pub state: Option<OpenDifferenceState>,
    pub employee_id: Option<Uuid>,
    /// A part of the name or of the employee number.
    pub q: Option<String>,
}

/// Needs `payroll.run.read`. Every open difference of the company, also of people who left.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    filter: &OpenDifferenceFilter,
    page: &PageRequest,
) -> Result<OpenAttendanceDifferencePage, AppError> {
    let month = month_filter("month", filter.month.as_deref())?;
    let salary_month = month_filter("salary_month", filter.salary_month.as_deref())?;
    let needle = crate::open_payments::needle(filter.q.as_deref())?;
    let after = page.cursor.as_deref().map(parse_cursor).transpose()?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let mut days = attendance::sheet::open_days(&mut tx, filter.legal_entity_id).await?;
    let added = added_by_person(&days);
    days.retain(|day| {
        month.is_none_or(|month| day.month == month)
            && filter.employee_id.is_none_or(|id| day.employee == id)
            && salary_month.is_none_or(|month| day.salary_month == Some(month))
    });
    let mut items = read(module, &mut tx, (days, added), None).await?;
    tx.commit().await?;

    items.retain(|item| {
        let him = &item.employee;
        filter.state.is_none_or(|state| item.state == state)
            && crate::open_payments::matches(
                needle.as_deref(),
                [&him.employee_code, &him.full_name_ar, &him.full_name_en],
            )
    });
    let sum = OpenDifferenceSum::of(&items);
    if let Some(after) = after {
        items.retain(|item| (item.work_date.as_naive(), item.difference_id) > after);
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = items.len() > limit;
    items.truncate(limit);
    let page = match (more, items.last()) {
        (true, Some(last)) => {
            let day = last.work_date.as_naive();
            PageInfo::more(format!("{day}_{}", last.difference_id))
                .map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    Ok(OpenAttendanceDifferencePage { sum, items, page })
}

/// Something of `employee` is open and no run has it. For his final settlement: he may never be in a run again.
/// No permission check: the caller checks its own.
pub async fn waits_for_somebody(tx: &mut TenantTx, employee: Uuid) -> Result<bool, AppError> {
    waits_beside(tx, employee, InSettlement::default()).await
}

/// [`waits_for_somebody`] without what his settlement has an answer for (T-0290).
pub async fn waits_beside(
    tx: &mut TenantTx,
    employee: Uuid,
    settlement: InSettlement<'_>,
) -> Result<bool, AppError> {
    let mut days = attendance::sheet::open_days(tx, None).await?;
    days.retain(|day| day.employee == employee && !settlement.answers(day));
    if days.is_empty() {
        return Ok(false);
    }
    let holders = attendance_difference::holders(tx, &[employee]).await?;
    Ok(days.iter().any(|day| !holders.contains_key(&day.id)))
}

/// What [`waits_for_somebody`] found, with what it is worth where that is known (T-0293). None = nothing. No permission check: the caller
/// checks its own.
pub async fn sum_of_person(
    tx: &mut TenantTx,
    employee: Uuid,
) -> Result<Option<OpenDifferenceSum>, AppError> {
    sum_beside(tx, employee, None).await
}

/// The first of the month a day belongs to, and the day.
pub type MonthAndDay = (NaiveDate, NaiveDate);

/// The differences a settlement that stands has an answer for.
#[derive(Debug, Clone, Copy, Default)]
pub struct InSettlement<'a> {
    pub handled: &'a [Uuid],
    /// Those of them it does not take.
    pub not_taken: &'a [Uuid],
    /// The days whose attendance it leaves out: their sheet was dismissed, so a change of one is open for nobody (q1200-4).
    pub left_out: &'a [MonthAndDay],
}

impl InSettlement<'_> {
    fn answers(&self, day: &OpenDay) -> bool {
        self.handled.contains(&day.id) || self.left_out.contains(&(day.month, day.date))
    }
}

/// [`sum_of_person`] without what `settlement` has an answer for (T-0290). Nothing is measured against a day that it does not take, also not
/// against one that was added to a salary and is not in it: a later change of such a day gives nothing back (q1142-8).
pub async fn sum_beside(
    tx: &mut TenantTx,
    employee: Uuid,
    settlement: Option<InSettlement<'_>>,
) -> Result<Option<OpenDifferenceSum>, AppError> {
    let answered = settlement.unwrap_or_default();
    let mut days = attendance::sheet::open_days(tx, None).await?;
    days.retain(|day| day.employee == employee && !answered.answers(day));
    if days.is_empty() {
        return Ok(None);
    }
    let holders = attendance_difference::holders(tx, &[employee]).await?;
    days.retain(|day| !holders.contains_key(&day.id));
    if days.is_empty() {
        return Ok(None);
    }
    let mut aside = Vec::new();
    if let Some(settlement) = settlement {
        aside.extend(settlement.not_taken);
        // While a later run covers him it takes what was added.
        let waits = corrections::waits_for(tx, &[employee]).await?;
        if waits.get(&employee) == Some(&PayslipCorrectionWaitsFor::FinalSettlement) {
            aside.extend(added_by_person(&days).remove(&employee).unwrap_or_default());
        }
    }
    let unpaid_types = leave::payroll::unpaid_type_codes(tx).await?;
    let mut amounts = Vec::with_capacity(days.len());
    for day in &days {
        let worth = attendance_difference::worth(tx, day, &aside, &unpaid_types).await?;
        amounts.push((worth, day.overtime_waiting_minutes));
    }
    Ok(Some(OpenDifferenceSum::of_amounts(amounts)))
}

/// The days of each person that HR added to a salary, also those a payslip took.
fn added_by_person(days: &[OpenDay]) -> HashMap<Uuid, Vec<Uuid>> {
    let mut added: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for day in days.iter().filter(|day| day.salary_month.is_some()) {
        added.entry(day.employee).or_default().push(day.id);
    }
    added
}

/// What the check of `(legal entity, month)` names before its run. Read it in the transaction in which the run
/// was calculated; `stored` = somebody created that run, so its id exists after the transaction too.
pub(crate) async fn before_run(
    module: &Payroll,
    tx: &mut TenantTx,
    (entity, month): (Uuid, NaiveDate),
    stored: bool,
) -> Result<Vec<OpenAttendanceDifference>, AppError> {
    let mut days = attendance::sheet::open_days(tx, Some(entity)).await?;
    let added = added_by_person(&days);
    days.retain(|day| day.month < month);
    let run = RunOfCheck {
        entity,
        month,
        stored,
    };
    read(module, tx, (days, added), Some(run)).await
}

/// The run a month check is about.
#[derive(Debug, Clone, Copy)]
struct RunOfCheck {
    entity: Uuid,
    month: NaiveDate,
    stored: bool,
}

/// One run as this module needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Run {
    id: Uuid,
    month: NaiveDate,
    status: RunStatus,
}

/// The runs of the company by legal entity and first day of the month.
async fn runs(tx: &mut TenantTx) -> Result<HashMap<(Uuid, NaiveDate), Run>, AppError> {
    let rows: Vec<(Uuid, Uuid, NaiveDate, String)> = sqlx::query_as(
        "SELECT id, legal_entity_id, period_start, status FROM payroll_runs WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the runs of differences"))?;
    rows.into_iter()
        .map(|(id, entity, month, status)| {
            let status = RunStatus::from_db(&status).ok_or_else(AppError::internal)?;
            Ok(((entity, month), Run { id, month, status }))
        })
        .collect()
}

/// What else decides the state of a difference.
#[derive(Debug, Clone, Copy, Default)]
struct Facts {
    /// It has an amount.
    priced: bool,
    /// The run of the month of the day is locked.
    paid: bool,
    /// He left, and no later run covers him.
    left: bool,
    /// His final settlement up to that day is confirmed (q1144-9).
    settled: bool,
    /// His final settlement was sent with it (T-0290).
    claimed: bool,
    held_back: Option<(CarryReason, Run)>,
}

/// What `day` waits for, and the run it is about; None when it is settled. `holder` = the run with a payslip
/// that has it, `target` = the run of its salary month, `held_back` = the run that named it without taking it,
/// `left` = he is in no later run.
fn state_of(
    day: &OpenDay,
    holder: Option<Run>,
    target: Option<Run>,
    facts: Facts,
) -> Option<(OpenDifferenceState, Option<Run>)> {
    use OpenDifferenceState::{
        AfterSettlement, ConsentMissing, FinalSettlement, InRun, NoRun, NotInRun, NotPriced,
        OverLimit, Passed, Undecided,
    };

    if let Some(run) = holder {
        return (run.status != RunStatus::Locked).then_some((InRun, Some(run)));
    }
    if facts.claimed {
        return Some((FinalSettlement, None));
    }
    if day.salary_month.is_none() {
        return Some((Undecided, None));
    }
    if !facts.priced && facts.paid {
        return Some((NotPriced, None));
    }
    if facts.left {
        let state = if facts.settled {
            AfterSettlement
        } else {
            FinalSettlement
        };
        return Some((state, None));
    }
    if let Some((reason, run)) = facts.held_back {
        let state = match reason {
            CarryReason::ConsentMissing => ConsentMissing,
            _ => OverLimit,
        };
        return Some((state, Some(run)));
    }
    Some(match target {
        None => (NoRun, None),
        Some(run) if run.status.is_open() => (NotInRun, Some(run)),
        Some(run) => (Passed, Some(run)),
    })
}

async fn read(
    module: &Payroll,
    tx: &mut TenantTx,
    (days, mut added): (Vec<OpenDay>, HashMap<Uuid, Vec<Uuid>>),
    check: Option<RunOfCheck>,
) -> Result<Vec<OpenAttendanceDifference>, AppError> {
    if days.is_empty() {
        return Ok(Vec::new());
    }
    let runs = runs(tx).await?;
    let by_id: HashMap<Uuid, Run> = runs.values().map(|run| (run.id, *run)).collect();
    let employees: HashSet<Uuid> = days.iter().map(|day| day.employee).collect();
    let employees: Vec<Uuid> = employees.into_iter().collect();
    let holders = attendance_difference::holders(tx, &employees).await?;
    // What a payslip took stays ADDED.
    for his in added.values_mut() {
        his.retain(|id| !holders.contains_key(id));
    }
    let held_back = attendance_difference::held_back(tx, &employees).await?;
    let waits = corrections::waits_for(tx, &employees).await?;
    let claimed = crate::settlement_differences::claimed_of(tx, &employees).await?;
    let ends: HashMap<Uuid, NaiveDate> = people::directory::employee_facts_of(tx, &employees)
        .await?
        .into_iter()
        .filter_map(|person| Some((person.id, person.end_date?)))
        .collect();
    let settled_to = match &module.leavers {
        Some(leavers) => leavers.settled_to(tx, &employees).await?,
        None => HashMap::new(),
    };
    let left_out = match &module.leavers {
        Some(leavers) => leavers.days_left_out(tx, &employees).await?,
        None => HashSet::new(),
    };
    let unpaid_types = leave::payroll::unpaid_type_codes(tx).await?;
    // The run of the check, also when the check made it for itself.
    let own_run = check.and_then(|run| runs.get(&(run.entity, run.month)).copied());
    let is_own = |run: Run| own_run == Some(run);

    let mut open = Vec::new();
    for day in days {
        let holder = holders.get(&day.id).and_then(|run| by_id.get(run)).copied();
        let settled = holder.is_some_and(|run| run.status == RunStatus::Locked);
        // HR added it to this very month and its run has it: nothing to tell.
        let expected = holder.is_some_and(|run| is_own(run) && day.salary_month == Some(run.month));
        // His settlement goes on without the attendance of that day (q1200-4).
        let nobodys = holder.is_none() && left_out.contains(&(day.employee, day.month, day.date));
        if settled || expected || nobodys {
            continue;
        }
        let left = waits.get(&day.employee) == Some(&PayslipCorrectionWaitsFor::FinalSettlement);
        // A settlement up to an earlier day was for the time before he came back.
        let settled = left
            && ends
                .get(&day.employee)
                .zip(settled_to.get(&day.employee))
                .is_some_and(|(end, settled)| end <= settled);
        // What was added and is not in it was never taken: nothing is measured against it (q1142-8).
        let aside = added.get(&day.employee).filter(|_| settled);
        let aside = aside.map_or(&[][..], Vec::as_slice);
        let worth = attendance_difference::worth(tx, &day, aside, &unpaid_types).await?;
        let paid = runs
            .get(&(day.entity, day.month))
            .is_some_and(|run| run.status == RunStatus::Locked);
        let target = day
            .salary_month
            .and_then(|month| runs.get(&(day.entity, month)))
            .copied();
        let facts = Facts {
            priced: worth.is_some(),
            paid,
            claimed: claimed.contains(&day.id),
            left,
            settled,
            held_back: held_back
                .get(&day.id)
                .and_then(|(reason, run)| Some((*reason, *by_id.get(run)?))),
        };
        let Some((state, run)) = state_of(&day, holder, target, facts) else {
            continue;
        };
        // Told in the month HR added it to (the payslip warns too); a later check does not repeat it.
        let told = state == OpenDifferenceState::NotPriced
            && target.is_some_and(|run| run.status == RunStatus::Locked);
        if told && check.is_some() {
            continue;
        }
        open.push((day, state, run, worth));
    }

    let people: HashSet<Uuid> = open.iter().map(|(day, ..)| day.employee).collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let org = module.attendance.approvals.org.clone();
    let names = org.names(tx, &people).await?;
    let today = module.today();
    // The run a check calculated for itself is gone after it.
    let gone = |run: Run| is_own(run) && check.is_some_and(|check| !check.stored);
    open.into_iter()
        .map(|(day, state, run, worth)| {
            let employee = names.get(&day.employee).cloned();
            Ok(OpenAttendanceDifference {
                difference_id: day.id,
                legal_entity_id: day.entity,
                employee: employee.ok_or_else(AppError::internal)?,
                work_date: CivilDate::from_naive(day.date),
                month: month_text(day.month),
                state,
                amount: worth.map(|(amount, _)| Money::from_halalas(amount)),
                by_hand: worth
                    .filter(|(_, by_hand)| *by_hand != 0)
                    .map(|(_, by_hand)| Money::from_halalas(by_hand)),
                overtime_waiting_minutes: day.overtime_waiting_minutes,
                salary_month: day.salary_month.map(month_text),
                run_month: run.map(|run| month_text(run.month)),
                run_id: run.filter(|run| !gone(*run)).map(|run| run.id),
                left_on: ends.get(&day.employee).copied().map(CivilDate::from_naive),
                since: Timestamp::from_datetime(day.created_at),
                days_waiting: (today - local_date(day.created_at)).num_days().max(0),
            })
        })
        .collect()
}

pub(crate) fn month_text(month: NaiveDate) -> String {
    month.format("%Y-%m").to_string()
}

/// The first day of the month in a filter.
pub(crate) fn month_filter(field: &str, text: Option<&str>) -> Result<Option<NaiveDate>, AppError> {
    text.map(|text| {
        attendance::report::parse_month(text)
            .map(|(first, _)| first)
            .ok_or_else(|| invalid(field, "INVALID_FORMAT"))
    })
    .transpose()
}

fn parse_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    cursor
        .split_once('_')
        .and_then(|(date, id)| Some((date.parse().ok()?, Uuid::try_parse(id).ok()?)))
        .ok_or_else(|| invalid("cursor", "INVALID_VALUE"))
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};

    use super::*;

    fn first(month: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, 1).unwrap()
    }

    fn day(salary_month: Option<u32>) -> OpenDay {
        OpenDay {
            id: Uuid::from_u128(1),
            employee: Uuid::from_u128(2),
            entity: Uuid::from_u128(3),
            date: first(9),
            month: first(9),
            version: Uuid::from_u128(4),
            salary_month: salary_month.map(first),
            overtime_waiting_minutes: 0,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
        }
    }

    /// q1127-1: two changed days of overtime paid by hand, one for and one against him, are two figures and never a silent 0.
    #[test]
    fn what_is_settled_by_hand_is_said_beside_the_sums() {
        let halalas = |sum: OpenDifferenceSum| {
            let sides = [sum.to_pay, sum.to_take].map(|side| side.halalas());
            let by_hand = [sum.by_hand_to_pay, sum.by_hand_to_take]
                .map(|side| side.map(|side| side.halalas()));
            let waiting = sum.overtime_waiting_minutes;
            (sum.count, sum.without_amount, sides, by_hand, waiting)
        };
        assert_eq!(
            halalas(OpenDifferenceSum::of_amounts([
                (Some((0, 7_083)), 0),
                (Some((20_000, -7_083)), 90),
                (Some((-500, 0)), 0),
                (None, 30),
            ])),
            (4, 1, [20_000, -500], [Some(7_083), Some(-7_083)], 120)
        );
        let plain = OpenDifferenceSum::of_amounts([(Some((20_000, 0)), 0)]);
        assert_eq!(halalas(plain), (1, 0, [20_000, 0], [None, None], 0));
        let sent = serde_json::to_value(plain).unwrap();
        assert!(sent.get("by_hand_to_pay").is_none() && sent.get("by_hand_to_take").is_none());
    }

    fn run(month: u32, status: RunStatus) -> Option<Run> {
        Some(Run {
            id: Uuid::from_u128(u128::from(month)),
            month: first(month),
            status,
        })
    }

    #[test]
    fn every_open_difference_says_what_it_waits_for() {
        use OpenDifferenceState::{
            AfterSettlement, ConsentMissing, FinalSettlement, InRun, NoRun, NotInRun, NotPriced,
            OverLimit, Passed, Undecided,
        };
        use RunStatus::{Approved, Calculated, Draft, Locked, Reviewed};
        let state = |salary, holder, target, facts| {
            state_of(&day(salary), holder, target, facts).map(|(state, _)| state)
        };
        let known = Facts {
            priced: true,
            paid: true,
            ..Facts::default()
        };
        let unpriced = Facts {
            paid: true,
            ..Facts::default()
        };
        assert_eq!(state(None, None, None, known), Some(Undecided));
        assert_eq!(state(None, None, None, unpriced), Some(Undecided));
        assert_eq!(state(Some(10), None, None, known), Some(NoRun));
        for open in [Draft, Calculated] {
            let target = run(10, open);
            assert_eq!(state(Some(10), None, target, known), Some(NotInRun));
        }
        for closed in [Reviewed, Approved, Locked] {
            let target = run(10, closed);
            assert_eq!(state(Some(10), None, target, known), Some(Passed));
        }
        // October was locked without it and December has it.
        let december = run(12, Calculated);
        let october = run(10, Locked);
        assert_eq!(state(Some(10), december, october, known), Some(InRun));
        // Paid: it is not open any more.
        assert_eq!(state(Some(10), run(12, Locked), october, known), None);
        assert_eq!(state(Some(10), None, None, unpriced), Some(NotPriced));
        // September is not paid yet: its payslip will give the amount.
        assert_eq!(state(Some(10), None, None, Facts::default()), Some(NoRun));
        // The run named it and left it out; that says more than "calculate again".
        for (reason, expected) in [
            (CarryReason::ConsentMissing, ConsentMissing),
            (CarryReason::Art93HalfWageCap, OverLimit),
        ] {
            let back = Facts {
                held_back: run(10, Calculated).map(|run| (reason, run)),
                ..known
            };
            let target = run(10, Calculated);
            assert_eq!(state(Some(10), None, target, back), Some(expected));
            assert_eq!(state(Some(10), target, target, back), Some(InRun));
            let gone = Facts { left: true, ..back };
            assert_eq!(state(Some(10), None, target, gone), Some(FinalSettlement));
            assert_eq!(state(None, None, None, gone), Some(Undecided));
            // His settlement is confirmed without it (q1144-9).
            let settled = Facts {
                settled: true,
                ..gone
            };
            assert_eq!(
                state(Some(10), None, target, settled),
                Some(AfterSettlement)
            );
            assert_eq!(state(None, None, None, settled), Some(Undecided));
            // His settlement was sent with it, decided or not.
            let claimed = Facts {
                claimed: true,
                ..settled
            };
            assert_eq!(state(None, None, None, claimed), Some(FinalSettlement));
        }
    }
}
