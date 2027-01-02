//! The days whose attendance and leave a run counts (T-0288 S1, migration 0154).
//!
//! - **The rule.** A run counts from the day after the last day the run before it counted, to the cut-off day of its pay group
//!   in its own month: the last day of a shorter month, the month end without a cut-off, or the day set by hand for this month
//!   ([`set_window`]). The first run of a group begins on the first of its month. So no day is in two runs and none between two.
//! - **The salary is that of the calendar month.** Only absence, lateness, unpaid leave and reduced sick days follow the window,
//!   and together they never take more than the salary of the month ([`crate::calc::EmployeeMonth::within_the_salary`]).
//! - **Each person has his own first day** ([`of_people`]): the day after the last run that covered him, in whatever group. So a
//!   move between groups with other cut-off days loses no day and counts none twice.
//! - **Stored when the run is opened** ([`store`]), and never changed once the run was sent or locked (trigger of 0154). A run
//!   without a stored window counts its calendar month, as every run before 0154.
//! - **The confirmed sheet** of a group with such days is its own, with these days ([`crate::sheet_places`], S2).
//! - **Not counted yet**: the days a leaver worked after the cut-off of his last run (S3). His payslip says so
//!   ([`PayslipWindow::not_counted`], [`DAYS_NOT_COUNTED`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use access::Caller;
use attendance::sheet::SheetOf;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use people::payroll::PayrollEmployee;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::group_rights::{GroupRight, on_group};
use crate::pay_group_settings::{self, PayGroupSettings, pay_date};
use crate::pay_groups::month_of;
use crate::runs::{PayrollRun, RunStatus};
use crate::{Payroll, conflict, field_error, invalid, query_failed};

pub const WINDOW_SET: Action = Action::new("payroll.pay_group.set_window");

/// Warning: days of his that no run counts; `facts.attendance.window.not_counted` names them.
pub const DAYS_NOT_COUNTED: &str = "ATTENDANCE_DAYS_NOT_COUNTED";
/// Warning: the absence, leave and lateness of a window cost more than the salary of the month; what was not taken is in
/// `facts.attendance.window.not_taken`, and no later run takes it.
pub const OVER_SALARY: &str = "ATTENDANCE_OVER_SALARY";

/// 409 detail code: an attendance sheet with the days that would change is confirmed; its days stay where they were confirmed.
pub const SHEET_CONFIRMED: &str = "SHEET_CONFIRMED";
/// 409 detail code: a run of the group is neither locked nor skipped.
pub const GROUP_RUN_OPEN: &str = "GROUP_RUN_OPEN";
/// 409 detail code: the run of that month was sent, or was locked before.
pub const GROUP_RUN_SENT: &str = "GROUP_RUN_SENT";
/// 409 `month`: the next month of somebody was counted already, in another pay group, from another day than the one after.
pub const NEXT_MONTH_COUNTED: &str = "NEXT_MONTH_COUNTED";
/// 409 detail code: the group has a run of a later month, which begins where this one ended.
pub const LATER_MONTH_OPENED: &str = "LATER_MONTH_OPENED";

const CUTOFF_DAYS: std::ops::RangeInclusive<i32> = 1..=31;
/// Months ahead of today for which a window can be set by hand.
const MONTHS_AHEAD: u32 = 12;
/// Windows of a preview.
const PREVIEW_MONTHS: usize = 3;

pub(crate) type Span = (NaiveDate, NaiveDate);

// --- what is sent ---------------------------------------------------------------------------------------------------

/// A first and a last day, both counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceWindow {
    pub from: CivilDate,
    pub to: CivilDate,
}

impl AttendanceWindow {
    pub(crate) fn of((from, to): Span) -> Self {
        AttendanceWindow {
            from: CivilDate::from_naive(from),
            to: CivilDate::from_naive(to),
        }
    }

    pub(crate) fn days(self) -> Span {
        (self.from.as_naive(), self.to.as_naive())
    }
}

/// The days of a payslip whose attendance and leave were counted, when they are not those of its month (T-0288).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipWindow {
    pub from: CivilDate,
    pub to: CivilDate,
    /// Days of his that no run counts: between the last run that counted him and this one, when a month had no run or was skipped; and of a
    /// leaver after the cut-off of his last run. Not sent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_counted: Vec<AttendanceWindow>,
    /// Halalas: what these days cost above the salary of the month. It was not taken, and no later run takes it.
    #[serde(default, skip_serializing_if = "nothing")]
    pub not_taken: Money,
}

fn nothing(amount: &Money) -> bool {
    amount.halalas() == 0
}

/// The days one month of a pay group counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupWindow {
    /// `YYYY-MM`: the month whose salary is paid.
    pub month: String,
    pub from: CivilDate,
    pub to: CivilDate,
    /// How many days it has: another number than usual in the first month after a change.
    pub days: i64,
    /// The last day was set by hand for this month.
    pub set_by_hand: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupWindowPreview {
    /// The next three months without a run, in order.
    pub items: Vec<PayGroupWindow>,
}

/// Another last day for one month.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupWindowInput {
    /// A day of that month; null = the cut-off day again.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "pay_group_settings::stated")]
    pub to: Option<CivilDate>,
    /// The `version` of the group's settings the caller read.
    pub expected_version: i32,
}

// --- the rule -------------------------------------------------------------------------------------------------------

pub(crate) fn after(month: NaiveDate) -> NaiveDate {
    month.checked_add_months(Months::new(1)).unwrap_or(month)
}

pub(crate) fn before(month: NaiveDate) -> NaiveDate {
    month.checked_sub_months(Months::new(1)).unwrap_or(month)
}

pub(crate) fn next_day(day: NaiveDate) -> NaiveDate {
    day.succ_opt().unwrap_or(day)
}

pub(crate) fn month_end(month: NaiveDate) -> NaiveDate {
    after(month).pred_opt().unwrap_or(month)
}

/// What decides the last day of a month.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Ends {
    cutoff: Option<i32>,
    by_hand: BTreeMap<NaiveDate, NaiveDate>,
}

impl Ends {
    fn of(&self, month: NaiveDate) -> NaiveDate {
        let by_hand = self.by_hand.get(&month).copied();
        by_hand
            .or_else(|| pay_date(month, self.cutoff?))
            .unwrap_or_else(|| month_end(month))
    }

    /// The days the month starting `month` counts. `last` = (month, last day counted) of the group's latest run before it. When months
    /// are missing between the two, a run begins on the first of its month; `bridge` = as if the months between had run (a
    /// trial run, a look ahead).
    fn window(&self, last: Option<Span>, month: NaiveDate, bridge: bool) -> Span {
        let previous = before(month);
        let from = match last {
            Some((ran, end)) if ran == previous => next_day(end),
            Some((ran, _)) if ran < previous && bridge => next_day(self.of(previous)),
            _ => month,
        };
        (from, self.of(month))
    }
}

/// The latest run of a group that is no trial.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LastRun {
    pub id: Uuid,
    pub month: NaiveDate,
    /// The last day it counts.
    pub to: NaiveDate,
    status: RunStatus,
    days: Span,
}

impl LastRun {
    fn is_over(&self) -> bool {
        matches!(self.status, RunStatus::Locked | RunStatus::Skipped)
    }
}

/// The latest run of `group` before the month starting `month`, or of all its months.
async fn last_run(
    tx: &mut TenantTx,
    group: Uuid,
    month: Option<NaiveDate>,
) -> Result<Option<LastRun>, AppError> {
    type Row = (Uuid, NaiveDate, String, NaiveDate, NaiveDate);
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, period_start, status, COALESCE(window_from, period_start), COALESCE(window_to, period_end) \
         FROM payroll_runs WHERE tenant_id = $1 AND pay_group_id = $2 AND NOT is_trial \
           AND ($3::date IS NULL OR period_start < $3) ORDER BY period_start DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .bind(month)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the latest run of a pay group"))?;
    row.map(|(id, month, status, from, to)| {
        Ok(LastRun {
            id,
            month,
            to,
            status: RunStatus::from_db(&status).ok_or_else(AppError::internal)?,
            days: (from, to),
        })
    })
    .transpose()
}

async fn ends_of(tx: &mut TenantTx, group: Uuid) -> Result<Ends, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let cutoff: Option<i16> = sqlx::query_scalar(
        "SELECT cutoff_day FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(group)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the cut-off day of a pay group"))?
    .flatten();
    let by_hand: Vec<Span> = sqlx::query_as(
        "SELECT month, ends_on FROM payroll_pay_group_windows WHERE tenant_id = $1 AND pay_group_id = $2",
    )
    .bind(tenant)
    .bind(group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the windows set by hand"))?;
    Ok(Ends {
        cutoff: cutoff.map(i32::from),
        by_hand: by_hand.into_iter().collect(),
    })
}

// --- the window of a run --------------------------------------------------------------------------------------------

/// Writes the days the run `run_id` of `group` counts, from what the group chose now. Called in the transaction that opens the run,
/// under the month lock of its legal entity, and by [`set_window`]. A calculated run whose days change has to be calculated
/// again. The calendar month is stored as none.
pub(crate) async fn store(
    tx: &mut TenantTx,
    run_id: Uuid,
    group: Uuid,
    month: NaiveDate,
    trial: bool,
) -> Result<(), AppError> {
    let last = last_run(tx, group, Some(month)).await?;
    let ends = ends_of(tx, group).await?;
    let window = ends.window(last.map(|last| (last.month, last.to)), month, trial);
    let stored = (window != (month, month_end(month))).then_some(window);
    if !trial {
        refuse_counted_after(tx, group, month, window.1).await?;
    }
    let (from, to) = stored.unzip();
    sqlx::query(
        "UPDATE payroll_runs SET window_from = $3, window_to = $4, \
           needs_recalculation = needs_recalculation OR status = 'CALCULATED' \
         WHERE tenant_id = $1 AND id = $2 AND (window_from, window_to) IS DISTINCT FROM ($3, $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(from)
    .bind(to)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("store the days a run counts"))?;
    Ok(())
}

/// 409 `month` [`NEXT_MONTH_COUNTED`], with a detail `employee:<id>` for each of them, when `group` would count the month starting
/// `month` up to `to` and the next month of one of its people was counted already, by the sent or locked run of another group, from
/// another day than the one after: days of his would be counted twice, or never.
async fn refuse_counted_after(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
    to: NaiveDate,
) -> Result<(), AppError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT e.id, e.legal_entity_id FROM payroll_runs r \
         JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         JOIN employees e ON e.tenant_id = p.tenant_id AND e.id = p.employee_id \
         WHERE r.tenant_id = $1 AND r.period_start = $3 AND NOT r.is_trial AND r.pay_group_id <> $2 \
           AND r.status IN ('REVIEWED', 'APPROVED', 'LOCKED') AND e.hire_date <= $4 AND (e.end_date IS NULL OR e.end_date > $4) \
           AND COALESCE((p.facts->'attendance'->'window'->>'from')::date, r.period_start) <> $4 + 1 ORDER BY e.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .bind(after(month))
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which days of the next month were counted"))?;
    let mut of_entity: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for (employee, entity) in rows {
        of_entity.entry(entity).or_default().push(employee);
    }
    let mut his = Vec::new();
    for (entity, people) in of_entity {
        let groups = crate::pay_groups::employee_groups_at(tx, entity, month, &people).await?;
        his.extend(
            people
                .into_iter()
                .filter(|one| groups.get(one) == Some(&group)),
        );
    }
    if his.is_empty() {
        return Ok(());
    }
    let mut error = conflict(
        "The payroll run of the next month, in another pay group, counted days of somebody of this group from another day on. Set the last day of this month to the day before that, or open that run again first.",
        "month",
        NEXT_MONTH_COUNTED,
    );
    error.details.extend(
        his.iter()
            .map(|one| field_error(format!("employee:{one}"), NEXT_MONTH_COUNTED)),
    );
    Err(error)
}

/// [`store`] for the trial runs of `group`.
pub(crate) async fn store_trials(tx: &mut TenantTx, group: Uuid) -> Result<(), AppError> {
    let trials: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT id, period_start FROM payroll_runs WHERE tenant_id = $1 AND pay_group_id = $2 AND is_trial \
         ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the trial runs of a pay group"))?;
    for (run, month) in trials {
        store(tx, run, group, month, true).await?;
    }
    Ok(())
}

/// The days of the sheet of its own that a pay group has for a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OwnDays {
    pub days: Span,
    /// The group has a run of a later month and none of this one: no run will count these days any more, so they go to the end of the
    /// month. Without this, the days after the cut-off day of the month before its first run stood on no sheet.
    pub passed: bool,
}

/// The days of the month starting `month` on the sheet `group` has of its own; None: it counts the calendar month, and its people stand on
/// the sheet of their legal entity. Those of its run, else as if the months between had run. A confirmed sheet of its stands for the run
/// that will read it, so the next one begins the day after (q1096-4).
pub(crate) async fn own_days(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
) -> Result<Option<OwnDays>, AppError> {
    let whole = (month, month_end(month));
    let of_run = last_run(tx, group, Some(after(month))).await?;
    if let Some(run) = of_run.filter(|run| run.month == month) {
        let passed = false;
        let days = run.days;
        return Ok((days != whole).then_some(OwnDays { days, passed }));
    }
    let of_run = of_run.map(|last| (last.month, last.to));
    let of_sheet = attendance::sheet::last_confirmed_of(tx, group, month).await?;
    // By month: of one and the same month the run counts.
    let last = match (of_run, of_sheet) {
        (Some(run), Some(sheet)) if sheet.0 > run.0 => Some(sheet),
        (None, sheet) => sheet,
        (run, _) => run,
    };
    let ends = ends_of(tx, group).await?;
    let days = ends.window(last, month, true);
    if days == whole {
        return Ok(None);
    }
    let passed = last_run(tx, group, None)
        .await?
        .is_some_and(|latest| latest.month > month);
    let days = if passed {
        (ends.window(last, month, false).0, whole.1)
    } else {
        days
    };
    Ok(Some(OwnDays { days, passed }))
}

/// The sheet of the month before the one starting `month` is confirmed, `group` has no run of it, and its days end before the day before
/// `from`: the days between stand on no sheet.
pub(crate) async fn unpaid_gap(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
    from: NaiveDate,
) -> Result<bool, AppError> {
    let previous = before(month);
    let confirmed = attendance::sheet::last_confirmed_of(tx, group, month).await?;
    let Some((_, end)) = confirmed.filter(|(of, _)| *of == previous) else {
        return Ok(false);
    };
    let run = last_run(tx, group, Some(month)).await?;
    Ok(next_day(end) < from && run.is_none_or(|run| run.month != previous))
}

// --- the window of a person ----------------------------------------------------------------------------------------

/// The days each person of a run is counted for.
#[derive(Debug, Clone)]
pub(crate) struct PeopleWindows {
    month: Span,
    run: Span,
    own: HashMap<Uuid, Span>,
    not_counted: HashMap<Uuid, Vec<Span>>,
}

impl PeopleWindows {
    pub(crate) fn of(&self, employee: Uuid) -> Span {
        self.own.get(&employee).copied().unwrap_or(self.run)
    }

    /// His days go on until `last`, the last one a settlement pays: no later run counts those after the cut-off day (T-0290).
    pub(crate) fn until(&mut self, employee: Uuid, last: NaiveDate) {
        let (from, to) = self.of(employee);
        if to < last {
            self.own.insert(employee, (from, last));
            if let Some(missing) = self.not_counted.get_mut(&employee) {
                missing.retain(|(first, _)| *first <= to);
            }
        }
    }

    /// The days of `employee` inside his employment; None = not one.
    pub(crate) fn employed(&self, employee: &PayrollEmployee) -> Option<Span> {
        let (from, to) = self.of(employee.id);
        let first = employee.hire_date.max(from);
        let last = employee.end_date.map_or(to, |end| end.min(to));
        (first <= last).then_some((first, last))
    }

    /// The days before the month that are counted for each of `employees`, inside his employment; nobody without one.
    pub(crate) fn before_month(
        &self,
        employees: &[PayrollEmployee],
    ) -> Vec<(Uuid, NaiveDate, NaiveDate)> {
        let end = self.month.0.pred_opt().unwrap_or(self.month.0);
        employees
            .iter()
            .filter_map(|one| {
                let (first, last) = self.employed(one)?;
                (first <= end).then_some((one.id, first, last.min(end)))
            })
            .collect()
    }

    /// `employees` by the days they are counted for.
    pub(crate) fn groups(
        &self,
        employees: impl IntoIterator<Item = Uuid>,
    ) -> BTreeMap<Span, Vec<Uuid>> {
        let mut groups: BTreeMap<Span, Vec<Uuid>> = BTreeMap::new();
        for employee in employees {
            groups.entry(self.of(employee)).or_default().push(employee);
        }
        groups
    }

    /// Other days than those of the month: then what they cost is held to the salary of the month.
    pub(crate) fn differs(&self, employee: Uuid) -> bool {
        self.of(employee) != self.month
    }

    /// What his payslip keeps; None = the days of its month, all counted.
    pub(crate) fn kept(&self, employee: Uuid) -> Option<PayslipWindow> {
        let (from, to) = self.of(employee);
        let not_counted = self.not_counted.get(&employee);
        (self.differs(employee) || not_counted.is_some()).then(|| PayslipWindow {
            from: CivilDate::from_naive(from),
            to: CivilDate::from_naive(to),
            not_counted: not_counted
                .into_iter()
                .flatten()
                .map(|days| AttendanceWindow::of(*days))
                .collect(),
            not_taken: Money::from_halalas(0),
        })
    }

    /// The earliest day counted for anybody, when it is before the first day of the run.
    pub(crate) fn counted_from(&self) -> Option<NaiveDate> {
        let first = self.own.values().map(|(from, _)| *from).min()?;
        (first < self.run.0).then_some(first)
    }
}

/// The days `run` counts for each of `employees`: from the day after the last run that covered him, in whatever group. A run that was
/// ever locked keeps what its payslips say.
pub(crate) async fn of_people(
    tx: &mut TenantTx,
    run: &PayrollRun,
    employees: &[PayrollEmployee],
) -> Result<PeopleWindows, AppError> {
    let month = (run.period_start.as_naive(), run.period_end.as_naive());
    let window = run.attendance_window.days();
    let mut windows = PeopleWindows {
        month,
        run: window,
        own: HashMap::new(),
        not_counted: HashMap::new(),
    };
    let kept = if run.status == RunStatus::Locked || run.reopen_count > 0 {
        kept_by(tx, run).await?
    } else {
        HashMap::new()
    };
    // Whoever joined in this month was covered by nobody before.
    let asked: Vec<Uuid> = employees
        .iter()
        .filter(|one| one.hire_date < month.0 && !kept.contains_key(&one.id))
        .map(|one| one.id)
        .collect();
    let of = (run.legal_entity_id, run.pay_group_id, month.0);
    let covered = covered_to(tx, of, &asked).await?;
    for one in employees {
        let days = match kept.get(&one.id) {
            Some(Some(days)) => *days,
            // His payslip says nothing: it counted its month.
            Some(None) => month,
            None => match covered.get(&one.id) {
                Some(end) => (next_day(*end), window.1),
                None => window,
            },
        };
        if days != window {
            windows.own.insert(one.id, days);
        }
        let mut missing = Vec::new();
        if let Some(end) = one.end_date.filter(|end| *end <= month.1) {
            missing.push((one.hire_date.max(next_day(days.1)), end));
        }
        missing.retain(|(first, last)| first <= last);
        if !missing.is_empty() {
            windows.not_counted.insert(one.id, missing);
        }
    }
    for (employee, days) in between(tx, &windows, employees).await? {
        let missing = windows.not_counted.entry(employee).or_default();
        missing.insert(0, days);
    }
    Ok(windows)
}

/// The days between the last run that counted each of `employees` and the one of `windows`: a month had no run, or was skipped.
/// They are counted by no run; whoever has some is named with them. Nobody where no cut-off day is at work on either side: a missing
/// calendar month is missing as it always was.
async fn between(
    tx: &mut TenantTx,
    windows: &PeopleWindows,
    employees: &[PayrollEmployee],
) -> Result<Vec<(Uuid, Span)>, AppError> {
    let month = windows.month.0;
    let asked: Vec<Uuid> = employees
        .iter()
        .filter(|one| one.hire_date < month)
        .map(|one| one.id)
        .collect();
    if asked.is_empty() {
        return Ok(Vec::new());
    }
    // `latest`: the last run that really counted him, or is still open and will. `passed`: one of his group that was sent without him,
    // because he was recorded after it (q1103-2): it counted none of his days. The first one says where they begin, not a hire date years before
    // the company ran its salaries here (q1103-5).
    type Row = (Uuid, Option<NaiveDate>, Option<bool>, Option<NaiveDate>);
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT e.id, latest.last_day, latest.by_days, passed.first_day FROM employees e LEFT JOIN LATERAL ( \
           SELECT COALESCE(r.window_to, r.period_end) AS last_day, r.window_to IS NOT NULL AS by_days FROM payroll_runs r \
           WHERE r.tenant_id = e.tenant_id AND r.period_start < $3 AND NOT r.is_trial AND r.status <> 'SKIPPED' AND ( \
             EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = e.id) \
             OR EXISTS (SELECT 1 FROM payroll_run_exclusions x WHERE x.tenant_id = r.tenant_id AND x.run_id = r.id \
                        AND x.employee_id = e.id) \
             OR (r.status IN ('DRAFT', 'CALCULATED') AND e.legal_entity_id = r.legal_entity_id AND",
        crate::pay_groups::run_pays!("r", "e.id"),
        ")) ORDER BY r.period_start DESC, last_day DESC LIMIT 1) latest ON true \
         CROSS JOIN LATERAL (SELECT min(r.window_from) AS first_day FROM payroll_runs r \
           WHERE r.tenant_id = e.tenant_id AND r.period_start < $3 AND NOT r.is_trial AND r.window_to IS NOT NULL \
             AND r.window_to >= e.hire_date AND r.status IN ('REVIEWED', 'APPROVED', 'LOCKED') \
             AND NOT EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = e.id) \
             AND e.legal_entity_id = r.legal_entity_id AND",
        crate::pay_groups::run_pays!("r", "e.id"),
        ") passed WHERE e.tenant_id = $1 AND e.id = ANY($2)"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&asked)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the last days that were counted"))?;
    // The first day after those, and whether a cut-off day is at work.
    let latest: HashMap<Uuid, (NaiveDate, bool)> = rows
        .into_iter()
        .filter_map(|(employee, last, by_days, passed)| {
            let begins = last.map(next_day).or(passed)?;
            let by_days = by_days.unwrap_or(false) || passed.is_some();
            Some((employee, (begins, by_days)))
        })
        .collect();
    Ok(employees
        .iter()
        .filter_map(|one| {
            let (begins, by_days) = latest.get(&one.id).copied()?;
            let first = one.hire_date.max(begins);
            let end = windows.of(one.id).0.pred_opt()?;
            let end = one.end_date.map_or(end, |left| left.min(end));
            let at_work = by_days || windows.differs(one.id);
            (at_work && first <= end).then_some((one.id, (first, end)))
        })
        .collect())
}

/// The days the payslips of a run that was ever locked counted; None = it keeps none: those of its month.
async fn kept_by(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<HashMap<Uuid, Option<Span>>, AppError> {
    let rows: Vec<(Uuid, Option<NaiveDate>, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT employee_id, (facts->'attendance'->'window'->>'from')::date, (facts->'attendance'->'window'->>'to')::date \
         FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the days payslips counted"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, from, to)| (employee, from.zip(to)))
        .collect())
}

/// The last day the runs of the month before `month` covered each of `employees`: a run with his payslip or that left him out, or the run of his
/// group in that month in any state. When his other group has not opened that month yet, where its run will end.
pub(crate) async fn covered_to(
    tx: &mut TenantTx,
    (entity, group, month): (Uuid, Uuid, NaiveDate),
    employees: &[Uuid],
) -> Result<HashMap<Uuid, NaiveDate>, AppError> {
    if employees.is_empty() {
        return Ok(HashMap::new());
    }
    let previous = before(month);
    let rows: Vec<(Uuid, NaiveDate)> = sqlx::query_as(concat!(
        "SELECT e.id, max(COALESCE(r.window_to, r.period_end)) FROM employees e \
         JOIN payroll_runs r ON r.tenant_id = e.tenant_id AND r.period_start = $3 AND NOT r.is_trial \
         WHERE e.tenant_id = $1 AND e.id = ANY($2) AND ( \
           EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = e.id) \
           OR EXISTS (SELECT 1 FROM payroll_run_exclusions x WHERE x.tenant_id = r.tenant_id AND x.run_id = r.id \
                      AND x.employee_id = e.id) \
           OR (e.legal_entity_id = r.legal_entity_id AND",
        crate::pay_groups::run_pays!("r", "e.id"),
        ")) GROUP BY e.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(previous)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the days that earlier runs covered"))?;
    let mut covered: HashMap<Uuid, NaiveDate> = rows.into_iter().collect();
    let left: Vec<Uuid> = employees
        .iter()
        .copied()
        .filter(|one| !covered.contains_key(one))
        .collect();
    if left.is_empty() {
        return Ok(covered);
    }
    let groups = crate::pay_groups::employee_groups_at(tx, entity, previous, &left).await?;
    let others: BTreeSet<Uuid> = groups
        .values()
        .copied()
        .filter(|other| *other != group)
        .collect();
    for other in others {
        // A group that never ran covered nobody.
        if last_run(tx, other, Some(previous)).await?.is_none() {
            continue;
        }
        let end = ends_of(tx, other).await?.of(previous);
        let his = groups.iter().filter(|(_, of)| **of == other);
        covered.extend(his.map(|(employee, _)| (*employee, end)));
    }
    Ok(covered)
}

// --- what a group chose --------------------------------------------------------------------------------------------

/// The months of a group from here on.
pub(crate) struct Ahead {
    ends: Ends,
    last: Option<LastRun>,
    /// The month of today: the first one of a group without any run.
    now: NaiveDate,
}

pub(crate) async fn ahead(
    tx: &mut TenantTx,
    group: Uuid,
    today: NaiveDate,
) -> Result<Ahead, AppError> {
    Ok(Ahead {
        ends: ends_of(tx, group).await?,
        last: last_run(tx, group, None).await?,
        now: today.with_day(1).unwrap_or(today),
    })
}

impl Ahead {
    /// The first month without a run.
    fn first(&self) -> NaiveDate {
        self.last.map_or(self.now, |last| after(last.month))
    }

    fn shown(&self, month: NaiveDate, (from, to): Span) -> PayGroupWindow {
        PayGroupWindow {
            month: month_of(month),
            from: CivilDate::from_naive(from),
            to: CivilDate::from_naive(to),
            days: (to - from).num_days() + 1,
            set_by_hand: self.ends.by_hand.contains_key(&month),
        }
    }

    fn of(&self, month: NaiveDate) -> PayGroupWindow {
        let last = self.last.map(|last| (last.month, last.to));
        self.shown(month, self.ends.window(last, month, true))
    }

    /// The days of the open run, else of the first month without one.
    pub(crate) fn next(&self) -> PayGroupWindow {
        match self.last.filter(|last| !last.is_over()) {
            Some(open) => self.shown(open.month, open.days),
            None => self.of(self.first()),
        }
    }

    /// The next months without a run with the cut-off day `cutoff`.
    fn preview(mut self, cutoff: Option<i32>) -> PayGroupWindowPreview {
        self.ends.cutoff = cutoff;
        let months = std::iter::successors(Some(self.first()), |month| Some(after(*month)));
        PayGroupWindowPreview {
            items: months
                .take(PREVIEW_MONTHS)
                .map(|month| self.of(month))
                .collect(),
        }
    }

    fn open_run(&self) -> bool {
        self.last.is_some_and(|last| !last.is_over())
    }
}

/// Before the settings of a group are saved with `cutoff`: 400 `cutoff_day` OUT_OF_RANGE; 409 `cutoff_day` [`GROUP_RUN_OPEN`] when it
/// changes while a run is open. Whether it changes.
pub(crate) fn check_settings(ahead: &Ahead, cutoff: Option<i32>) -> Result<bool, AppError> {
    if cutoff.is_some_and(|day| !CUTOFF_DAYS.contains(&day)) {
        return Err(invalid("cutoff_day", "OUT_OF_RANGE"));
    }
    let changes = cutoff != ahead.ends.cutoff;
    if changes && ahead.open_run() {
        return Err(conflict(
            "A payroll run of this pay group is open. Lock or skip it first: the cut-off day counts from the next month.",
            "cutoff_day",
            GROUP_RUN_OPEN,
        ));
    }
    Ok(changes)
}

/// `group` counts other days than the calendar month in the month starting `month` or can in a later one: it has sheets of its own.
pub(crate) async fn has_own_sheets(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
) -> Result<bool, AppError> {
    let ends = ends_of(tx, group).await?;
    if ends.cutoff.is_some() || ends.by_hand.keys().any(|of| *of >= month) {
        return Ok(true);
    }
    Ok(own_days(tx, group, month).await?.is_some())
}

/// 409 `field` [`SHEET_CONFIRMED`] when a sheet of `group`, or the one of its legal entity, is confirmed for `month` or a later month
/// (None = from the first month without a run on): its people and days would stand on another sheet than the one they were
/// confirmed on. No confirmation passes until the transaction ends.
pub(crate) async fn refuse_confirmed(
    tx: &mut TenantTx,
    (ahead, group): (&Ahead, Uuid),
    month: Option<NaiveDate>,
    field: &str,
) -> Result<(), AppError> {
    let entity = crate::pay_groups::find(tx, group)
        .await?
        .ok_or_else(AppError::not_found)?
        .legal_entity_id;
    let of = SheetOf {
        entity,
        group: Some(group),
    };
    let month = month.unwrap_or_else(|| ahead.first());
    if attendance::sheet::confirmed_from(tx, of, month).await? {
        return Err(conflict(
            "An attendance sheet with these days is confirmed. Open it again first.",
            field,
            SHEET_CONFIRMED,
        ));
    }
    Ok(())
}

/// Needs `payroll.run.read`, or a role in the group. The days of the next three months without a run if the cut-off day were `day`
/// (None = the calendar month); nothing is saved. 404 unknown group; 400 `day` OUT_OF_RANGE.
pub async fn preview(
    module: &Payroll,
    caller: &Caller<'_>,
    pay_group_id: Uuid,
    day: Option<i32>,
) -> Result<PayGroupWindowPreview, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_group(&mut tx, caller, GroupRight::View, pay_group_id).await?;
    if day.is_some_and(|day| !CUTOFF_DAYS.contains(&day)) {
        return Err(invalid("day", "OUT_OF_RANGE"));
    }
    if crate::pay_groups::find(&mut tx, pay_group_id)
        .await?
        .is_none()
    {
        return Err(AppError::not_found());
    }
    let ahead = ahead(&mut tx, pay_group_id, module.today()).await?;
    tx.commit().await?;
    Ok(ahead.preview(day))
}

/// Sets the last day counted in one month, for this month only. Needs `payroll.component.manage`, or the role PAYROLL_ADMIN in the
/// group. 404 unknown group; 400 `month` INVALID_FORMAT or OUT_OF_RANGE (more than a year ahead), `to` OUT_OF_RANGE (not a day of
/// that month); 409 `expected_version` STALE_VERSION, `month` [`LATER_MONTH_OPENED`], [`GROUP_RUN_SENT`] or [`NEXT_MONTH_COUNTED`], `to`
/// [`SHEET_CONFIRMED`]. An open run of the month has to be calculated again. Audited with the old and the new day.
pub async fn set_window(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    pay_group_id: Uuid,
    month: &str,
    input: &PayGroupWindowInput,
) -> Result<PayGroupSettings, AppError> {
    let month = crate::runs::month_start(month)?;
    let to = input.to.map(|day| day.as_naive());
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_group(&mut tx, caller, GroupRight::ChangeSettings, pay_group_id).await?;
    pay_group_settings::held(&mut tx, pay_group_id, input.expected_version).await?;
    if to.is_some_and(|to| to < month || to > month_end(month)) {
        return Err(invalid("to", "OUT_OF_RANGE"));
    }
    let ahead = ahead(&mut tx, pay_group_id, module.today()).await?;
    let latest = ahead
        .now
        .checked_add_months(Months::new(MONTHS_AHEAD))
        .unwrap_or(ahead.now);
    if month > latest {
        return Err(invalid("month", "OUT_OF_RANGE"));
    }
    let mut open = None;
    if let Some(last) = ahead.last {
        if month < last.month {
            return Err(conflict(
                "This pay group has a payroll run of a later month, which begins where this one ended.",
                "month",
                LATER_MONTH_OPENED,
            ));
        }
        if month == last.month {
            // Held, so that it is not sent meanwhile.
            let run = crate::runs::lock_status(&mut tx, last.id).await?;
            if !run.status.is_open() || run.reopen_count > 0 {
                return Err(conflict(
                    "The payroll run of this month was sent or locked already.",
                    "month",
                    GROUP_RUN_SENT,
                ));
            }
            open = Some(run.id);
        }
    }
    let old = ahead.ends.by_hand.get(&month).copied();
    if old != to {
        refuse_confirmed(&mut tx, (&ahead, pay_group_id), Some(month), "to").await?;
        write(&mut tx, pay_group_id, month, to).await?;
        if let Some(run) = open {
            store(&mut tx, run, pay_group_id, month, false).await?;
        } else {
            let end = ends_of(&mut tx, pay_group_id).await?.of(month);
            refuse_counted_after(&mut tx, pay_group_id, month, end).await?;
        }
        store_trials(&mut tx, pay_group_id).await?;
        let day = |day: Option<NaiveDate>| json!({ "month": month_of(month), "to": day });
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: WINDOW_SET,
                entity_type: "payroll_pay_group",
                entity_id: Some(pay_group_id),
                before: Some(day(old)),
                after: Some(day(to)),
            },
        )
        .await?;
    }
    let settings = pay_group_settings::read(&mut tx, caller, pay_group_id, module.today()).await?;
    tx.commit().await?;
    Ok(settings)
}

async fn write(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
    to: Option<NaiveDate>,
) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    match to {
        Some(to) => sqlx::query(
            "INSERT INTO payroll_pay_group_windows (tenant_id, pay_group_id, month, ends_on) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (tenant_id, pay_group_id, month) DO UPDATE SET ends_on = EXCLUDED.ends_on",
        )
        .bind(tenant)
        .bind(group)
        .bind(month)
        .bind(to)
        .execute(&mut **tx)
        .await,
        None => sqlx::query(
            "DELETE FROM payroll_pay_group_windows WHERE tenant_id = $1 AND pay_group_id = $2 AND month = $3",
        )
        .bind(tenant)
        .bind(group)
        .bind(month)
        .execute(&mut **tx)
        .await,
    }
    .map_err(query_failed("save the window of a month"))?;
    sqlx::query(
        "UPDATE payroll_pay_groups SET settings_version = settings_version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(group)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("count a change of a pay group"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn cut(cutoff: Option<i32>) -> Ends {
        Ends {
            cutoff,
            by_hand: BTreeMap::new(),
        }
    }

    #[test]
    fn without_a_cut_off_the_window_is_the_month() {
        for month in [day(2027, 2, 1), day(2028, 2, 1), day(2027, 12, 1)] {
            let whole = (month, month_end(month));
            let last = Some((before(month), month_end(before(month))));
            assert_eq!(cut(None).window(None, month, false), whole);
            assert_eq!(cut(None).window(last, month, false), whole);
        }
    }

    #[test]
    fn the_examples_of_the_card() {
        let march = day(2027, 3, 1);
        let ran = |to| Some((day(2027, 2, 1), to));
        // Every month; the first month after none; 25 to none; 19 to 25; 25 to 19.
        for (ends, february_to, from, to) in [
            (
                Some(25),
                day(2027, 2, 25),
                day(2027, 2, 26),
                day(2027, 3, 25),
            ),
            (
                Some(25),
                day(2027, 2, 28),
                day(2027, 3, 1),
                day(2027, 3, 25),
            ),
            (None, day(2027, 2, 25), day(2027, 2, 26), day(2027, 3, 31)),
            (
                Some(25),
                day(2027, 2, 19),
                day(2027, 2, 20),
                day(2027, 3, 25),
            ),
            (
                Some(19),
                day(2027, 2, 25),
                day(2027, 2, 26),
                day(2027, 3, 19),
            ),
        ] {
            let window = cut(ends).window(ran(february_to), march, false);
            assert_eq!(window, (from, to));
        }
        // By hand: March ends on the 20th, and April begins on the 21st.
        let mut ends = cut(Some(25));
        ends.by_hand.insert(march, day(2027, 3, 20));
        let window = ends.window(ran(day(2027, 2, 25)), march, false);
        assert_eq!(window, (day(2027, 2, 26), day(2027, 3, 20)));
        let april = ends.window(Some((march, window.1)), day(2027, 4, 1), false);
        assert_eq!(april, (day(2027, 3, 21), day(2027, 4, 25)));
    }

    /// Every day of two years, one of them a leap year, is in exactly one window, whatever the cut-off is and however it changes.
    #[test]
    fn no_day_is_lost_or_counted_twice() {
        let choices = [
            None,
            Some(1),
            Some(19),
            Some(25),
            Some(28),
            Some(30),
            Some(31),
        ];
        for first in choices {
            for second in choices {
                let mut last = None;
                let mut expected = day(2027, 1, 1);
                let months = std::iter::successors(Some(expected), |month| Some(after(*month)));
                for (index, month) in months.take(24).enumerate() {
                    let mut ends = cut(if index % 7 < 4 { first } else { second });
                    if index == 9 {
                        ends.by_hand.insert(month, month.with_day(7).unwrap());
                    }
                    let (from, to) = ends.window(last, month, false);
                    assert_eq!(from, expected, "{first:?} {second:?} {month}");
                    assert!(from <= month && month <= to && to <= month_end(month));
                    expected = next_day(to);
                    last = Some((month, to));
                }
            }
        }
    }

    #[test]
    fn a_month_that_was_not_run_is_bridged_only_to_look_ahead() {
        let last = Some((day(2027, 1, 1), day(2027, 1, 25)));
        let march = day(2027, 3, 1);
        let cut = cut(Some(25));
        assert_eq!(cut.window(last, march, false).0, march);
        assert_eq!(cut.window(last, march, true).0, day(2027, 2, 26));
        // A group that never ran begins on the first of the month.
        assert_eq!(cut.window(None, march, true).0, march);
    }

    fn after_february(to: NaiveDate, status: RunStatus) -> Ahead {
        Ahead {
            ends: cut(None),
            last: Some(LastRun {
                id: Uuid::nil(),
                month: day(2027, 2, 1),
                to,
                status,
                days: (day(2027, 2, 1), to),
            }),
            now: day(2027, 4, 1),
        }
    }

    #[test]
    fn the_preview_shows_the_long_or_short_first_month() {
        let whole = after_february(day(2027, 2, 28), RunStatus::Locked);
        let days = |preview: PayGroupWindowPreview| -> Vec<(String, i64)> {
            let items = preview.items.into_iter();
            items.map(|one| (one.month, one.days)).collect()
        };
        let named = |days: [i64; 3]| {
            ["2027-03", "2027-04", "2027-05"]
                .map(str::to_owned)
                .into_iter()
                .zip(days)
                .collect::<Vec<_>>()
        };
        assert_eq!(days(whole.preview(Some(25))), named([25, 31, 30]));
        let cut = after_february(day(2027, 2, 25), RunStatus::Locked);
        assert_eq!(days(cut.preview(None)), named([34, 30, 31]));
    }

    #[test]
    fn a_cut_off_changes_only_without_an_open_run() {
        let answer = |ahead: &Ahead, cutoff| {
            check_settings(ahead, cutoff).map_err(|error| {
                let detail = error.details.into_iter().next().unwrap();
                (detail.field, detail.code)
            })
        };
        let said = |code: &str| Err(("cutoff_day".to_owned(), code.to_owned()));
        let over = after_february(day(2027, 2, 28), RunStatus::Locked);
        assert_eq!(answer(&over, Some(25)), Ok(true));
        assert_eq!(answer(&over, None), Ok(false));
        assert_eq!(answer(&over, Some(0)), said("OUT_OF_RANGE"));
        for status in [RunStatus::Draft, RunStatus::Reviewed, RunStatus::Approved] {
            let open = after_february(day(2027, 2, 28), status);
            assert_eq!(answer(&open, Some(25)), said(GROUP_RUN_OPEN));
            assert_eq!(answer(&open, None), Ok(false));
        }
    }

    #[test]
    fn a_window_by_hand_states_its_day() {
        let input = |value| serde_json::from_value::<PayGroupWindowInput>(value);
        assert!(input(json!({"to": null, "expected_version": 1})).is_ok());
        assert!(input(json!({"expected_version": 1})).is_err());
    }
}
