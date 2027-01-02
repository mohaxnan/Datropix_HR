//! Daily attendance and the monthly summary, COMPUTED on read (card T-0120 D3) from the shifts,
//! the punches, the approved corrections, and the leave module's approved leave and public
//! holidays ([`crate::AbsenceCalendar`]). Days are computed up to YESTERDAY (Saudi date): today is
//! still running, so a missing check-in is not an absence yet.
//!
//! The day borders and shift times of a person whose work location has its own time zone are read
//! in that zone (T-0249 S2, `crate::zones::LocationZones`); everybody else's in Saudi time, as before.
//! Such a person's days also end at the day before HIS local today ([`compute`], q709-2): a zone
//! west of Saudi Arabia is still in the Saudi "yesterday" for some hours after Saudi midnight.
//!
//! A half-day leave (T-0253 S2, [`crate::half_leave`]): the day is judged on its other half ([`compute`],
//! [`compute_judged`]). Only the reader of the monthly sheet ([`compute_days`]) still sees such a day as a whole
//! leave day, until the sheet stores the half (part B of the card).

use std::collections::{BTreeSet, HashMap};

use access::{Caller, Target};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::Serialize;
use uuid::Uuid;

use crate::book::{load_book, unit_chains};
use crate::compute::{
    AttendanceTotals, Away, Correction, DayFacts, DayPlan, DayResult, DayStatus, LateCountsFrom,
    OpenMode, PlanKind, away_minutes, compute_day, local_instant, union,
};
use crate::half_leave::{DayLeave, HalfLeaveDay, LeaveDayPart, day_leave};
use crate::outside::AcceptedPunches;
use crate::punches::{check_range, punches_between};
use crate::short_absence::AskedAway;
use crate::zones::LocationZones;
use crate::{
    ATTENDANCE_READ, AbsenceCalendar, Attendance, ensure_setup, invalid, query_failed,
    require_on_employee,
};

/// One computed day of one employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceDay {
    pub date: CivilDate,
    pub status: DayStatus,
    /// The shift that applied (null: none).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub shift_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out: Option<Timestamp>,
    /// Minutes after the shift start, counted in full once beyond the grace.
    pub late_minutes: i64,
    /// Minutes before the shift end, counted in full once beyond the grace.
    pub early_leave_minutes: i64,
    pub worked_minutes: i64,
    /// PRESENT with only one of check-in / check-out.
    pub missing_punch: bool,
    /// An approved attendance correction changed this day.
    pub corrected: bool,
    /// ON_LEAVE, or a day with `half_day_leave`: the leave type; `private` when the reader may not see the type
    /// (T-0178 R8, T-0247).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub leave_type_code: Option<String>,
    /// T-0253 S2: the half of this day that is approved leave. Not sent on any other day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub half_day_leave: Option<AttendanceHalfLeave>,
    /// T-0144: scheduled minutes not worked - an OPEN day's missing hours, or a FIXED period
    /// missed on a present day. Always sent.
    pub short_minutes: Option<i64>,
    /// T-0144: approved-mode overtime minutes (pattern does not need a prior assignment).
    pub overtime_minutes: Option<i64>,
    /// T-0144: overtime minutes waiting for HR review (never paid automatically).
    pub unapproved_overtime_minutes: Option<i64>,
    /// T-0144: work above the pattern's daily cap (flag).
    pub over_cap_minutes: Option<i64>,
    /// T-0144: exempt from punching on this day (status NOT_SCHEDULED, never judged).
    pub exempt: Option<bool>,
    /// T-0284: exempt from attendance deductions on this day: judged as every day, and nothing is deducted for it. Always
    /// sent.
    pub deduction_exempt: Option<bool>,
    /// T-0207: how many of the late, early-leave and short minutes above an approved short absence
    /// covers; the monthly sheet does not count them. Always sent.
    pub excused_minutes: Option<i64>,
    /// T-0237: ABSENT, and an approved short absence allows the whole day: nothing is deducted for it. Always sent.
    pub absence_excused: Option<bool>,
}

/// The half of a day that is approved leave (T-0253 S2). With `judged` the status and the minutes of the day are
/// those of its other half only: nothing is late, early or short inside the leave half, and ABSENT means that he
/// did not come for the other half (half a day).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceHalfLeave {
    pub day_part: LeaveDayPart,
    /// `HH:MM`, local time of the shift, as stored on the leave request.
    pub start_time: String,
    /// `HH:MM`.
    pub end_time: String,
    /// The half starts on the day after this date (the second half of a night shift).
    pub starts_next_day: bool,
    /// The half ends on the day after this date, midnight included.
    pub ends_next_day: bool,
    /// False: the schedule of the day changed after the leave was approved and the stored times are not a half
    /// of it any more. The day is then not judged at all (status ON_LEAVE).
    pub judged: bool,
}

impl From<HalfLeaveDay> for AttendanceHalfLeave {
    fn from(day: HalfLeaveDay) -> Self {
        const DAY: i32 = 24 * 60;
        let clock = |minute: i32| {
            let minute = minute.rem_euclid(DAY);
            format!("{:02}:{:02}", minute / 60, minute % 60)
        };
        AttendanceHalfLeave {
            day_part: day.half.part,
            start_time: clock(day.half.start_minute),
            end_time: clock(day.half.end_minute),
            starts_next_day: day.half.start_minute >= DAY,
            ends_next_day: day.half.end_minute >= DAY,
            judged: day.judged,
        }
    }
}

/// An employee's days and their totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeAttendance {
    pub employee_id: Uuid,
    pub from: CivilDate,
    /// The last computed day (at most yesterday).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub computed_to: Option<CivilDate>,
    pub days: Vec<AttendanceDay>,
    pub totals: AttendanceTotals,
}

/// One employee's totals of the month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceSummaryItem {
    pub employee_id: Uuid,
    pub totals: AttendanceTotals,
}

/// The monthly summary of the employees in the caller's scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceSummary {
    /// `YYYY-MM`.
    pub month: String,
    pub from: CivilDate,
    /// The last computed day (at most yesterday); null when the month has not started.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub computed_to: Option<CivilDate>,
    pub items: Vec<AttendanceSummaryItem>,
    pub page: PageInfo,
}

/// Needs `time.attendance.read` covering the employee. `from..=to` at most 62 days.
pub async fn employee_days(
    module: &Attendance,
    caller: &Caller<'_>,
    employee_id: Uuid,
    from: CivilDate,
    to: CivilDate,
) -> Result<EmployeeAttendance, AppError> {
    let (from, to) = check_range(from, to)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, ATTENDANCE_READ, employee_id).await?;
    ensure_setup(&mut tx).await?;
    let last = to.min(yesterday(module));
    let mut computed = compute_judged(module, &mut tx, &[employee], from, last).await?;
    let days = computed.remove(&employee_id).unwrap_or_default();
    // T-0247: a private leave type shows as `private` to a reader outside the circle.
    let leaves = days
        .iter()
        .filter_map(|judged| Some((employee_id, judged.day.leave_type_code.clone()?)))
        .collect();
    let mask = crate::leave_mask(module.calendar.as_ref(), &mut tx, caller, leaves).await?;
    tx.commit().await?;
    let mut totals = AttendanceTotals::default();
    let days = days
        .into_iter()
        .map(
            |JudgedDay {
                 mut day,
                 half_leave,
             }| {
                totals.add_beside(&day.for_totals(), half_leave.as_ref());
                day.leave_type_code = mask.shown_owned(employee_id, day.leave_type_code.as_deref());
                day.into_wire(half_leave)
            },
        )
        .collect();
    Ok(EmployeeAttendance {
        employee_id,
        from: CivilDate::from_naive(from),
        computed_to: (last >= from).then(|| CivilDate::from_naive(last)),
        days,
        totals,
    })
}

/// Needs `time.attendance.read`: the employees its scopes cover who were employed in the month
/// (`YYYY-MM`), by employee id; paged.
pub async fn monthly_summary(
    module: &Attendance,
    caller: &Caller<'_>,
    month: &str,
    page: &PageRequest,
) -> Result<AttendanceSummary, AppError> {
    let (from, to) = parse_month(month).ok_or_else(|| invalid("month", "INVALID_FORMAT"))?;
    let after = page
        .cursor
        .as_deref()
        .map(|c| Uuid::try_parse(c).map_err(|_| invalid("cursor", "INVALID_VALUE")))
        .transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ATTENDANCE_READ).await?;
    ensure_setup(&mut tx).await?;
    let mut employees = people::directory::employees_employed_between(&mut tx, from, to).await?;
    employees.sort_by_key(|e| e.id);
    employees.retain(|e| after.is_none_or(|after| e.id > after));
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    // T-0156: the subjects in one batched read (same rules as subject_of_employee per employee).
    let mut subjects = if grants.has_all() {
        HashMap::new()
    } else {
        let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
        people::directory::subjects_of(&mut tx, &ids).await?
    };
    let mut selected = Vec::new();
    let mut more = false;
    for employee in employees {
        let covered = grants.has_all()
            || match subjects.remove(&employee.id) {
                Some(subject) => grants.covers(&caller.principal, &Target::Subject(subject)),
                None => false,
            };
        if !covered {
            continue;
        }
        if selected.len() == limit {
            more = true;
            break;
        }
        selected.push(employee);
    }
    let last = to.min(yesterday(module));
    let computed = compute_judged(module, &mut tx, &selected, from, last).await?;
    tx.commit().await?;
    let items: Vec<AttendanceSummaryItem> = selected
        .iter()
        .map(|employee| {
            let mut totals = AttendanceTotals::default();
            for judged in computed.get(&employee.id).into_iter().flatten() {
                totals.add_beside(&judged.day.for_totals(), judged.half_leave.as_ref());
            }
            AttendanceSummaryItem {
                employee_id: employee.id,
                totals,
            }
        })
        .collect();
    let page = match (more, items.last()) {
        (true, Some(last)) => {
            PageInfo::more(last.employee_id.to_string()).map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    Ok(AttendanceSummary {
        month: format!("{:04}-{:02}", from.year(), from.month()),
        from: CivilDate::from_naive(from),
        computed_to: (last >= from).then(|| CivilDate::from_naive(last)),
        items,
        page,
    })
}

/// `YYYY-MM` → first and last day.
pub fn parse_month(month: &str) -> Option<(NaiveDate, NaiveDate)> {
    let (year, number) = month.split_once('-')?;
    if year.len() != 4 || number.len() != 2 {
        return None;
    }
    let first = NaiveDate::from_ymd_opt(year.parse().ok()?, number.parse().ok()?, 1)?;
    if !(2000..=2100).contains(&first.year()) {
        return None;
    }
    let next = first.checked_add_months(chrono::Months::new(1))?;
    Some((first, next.pred_opt()?))
}

/// The instants whose punches may belong to a day of `from..=to`, start inclusive, end exclusive, per
/// employee: the same schedules, days and punch windows as [`compute`] reads (T-0223).
pub async fn punch_spans(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<Uuid, (DateTime<Utc>, DateTime<Utc>)>, AppError> {
    let book = load_book(tx).await?;
    let units = unit_chains(tx, employees).await?;
    let zones = LocationZones::read(tx, employees).await?;
    let read_from = week_start(from);
    let mut spans = HashMap::new();
    for employee in employees {
        let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
        let window = |date: NaiveDate| {
            let resolved = book.resolve(employee.id, chain, date, false);
            let plan = book.plan(&resolved, date, book.ramadan(employee.id, date));
            zones.day(employee.id, plan, date).1
        };
        // A night shift may reach past the window of the day after it, so every day is asked.
        let days = read_from.iter_days().take_while(|date| *date <= to);
        let span = days
            .map(window)
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        if let Some(span) = span {
            spans.insert(employee.id, span);
        }
    }
    Ok(spans)
}

/// The local days `from..=to` as instants, the end exclusive.
pub fn days_span(from: NaiveDate, to: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    crate::punches::local_range(from, to)
}

fn yesterday(module: &Attendance) -> NaiveDate {
    let today = module.today();
    today.pred_opt().unwrap_or(today)
}

/// One computed day before it goes on the wire.
#[derive(Debug, Clone)]
pub struct ComputedDay {
    pub date: NaiveDate,
    pub shift_id: Option<Uuid>,
    pub leave_type_code: Option<String>,
    /// The late minutes before the company's rounding; `result` has them rounded.
    pub exact_late_minutes: i64,
    /// Without any short absence: what payroll read before T-0149 part 3.
    pub result: DayResult,
    /// The day with its approved short absences taken out, for the monthly sheet and for payroll (T-0207).
    pub with_absence: Option<WithAbsence>,
    /// The overtime minutes an approved request asks for (T-0207). It changes no number of the day: the monthly
    /// sheet offers them to HR.
    pub overtime_requested_minutes: Option<i64>,
    /// The working time his schedule plans, without breaks: of a work day he was present or absent on, else 0. Also 0 on a pattern of
    /// hours per week, which plans no day.
    pub planned_minutes: i64,
    /// Attendance deducts nothing on this day (T-0284). It changes no number of the day.
    pub deduction_exempt: bool,
    /// An approved short absence of the whole day was taken back (T-0237), and none is approved now.
    pub excuse_taken_back: bool,
}

impl ComputedDay {
    /// The day with its approved short absences taken out.
    pub fn settled(&self) -> &DayResult {
        self.with_absence
            .as_ref()
            .map_or(&self.result, |judged| &judged.result)
    }

    /// The day as the totals count it: without its short absences, but an absence allowed for the whole day costs
    /// nothing (T-0237).
    fn for_totals(&self) -> DayResult {
        DayResult {
            absence_excused: self.settled().absence_excused,
            ..self.result
        }
    }
}

/// A day judged with the approved short absences of its employee.
#[derive(Debug, Clone, Copy)]
pub struct WithAbsence {
    /// Before the company's rounding.
    pub exact_late_minutes: i64,
    pub result: DayResult,
}

/// A computed day with the half-day leave it was judged with (T-0253 S2).
#[derive(Debug, Clone)]
pub struct JudgedDay {
    pub day: ComputedDay,
    /// The day has one half on leave. `judged`: the numbers of `day` are those of the other half.
    pub half_leave: Option<HalfLeaveDay>,
}

/// How a read takes a half-day leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Halves {
    /// The day is judged on its other half.
    Judged,
    /// A whole leave day, as before T-0253 S2: the monthly sheet, which stores no half yet.
    WholeDay,
}

impl ComputedDay {
    fn into_wire(self, half_leave: Option<HalfLeaveDay>) -> AttendanceDay {
        let leave = (self.result.status == DayStatus::OnLeave || half_leave.is_some())
            .then_some(self.leave_type_code)
            .flatten();
        AttendanceDay {
            date: CivilDate::from_naive(self.date),
            status: self.result.status,
            shift_id: self.shift_id,
            check_in: self.result.check_in.map(Timestamp::from_datetime),
            check_out: self.result.check_out.map(Timestamp::from_datetime),
            late_minutes: self.result.late_minutes,
            early_leave_minutes: self.result.early_leave_minutes,
            worked_minutes: self.result.worked_minutes,
            missing_punch: self.result.missing_punch,
            corrected: self.result.corrected,
            leave_type_code: leave,
            half_day_leave: half_leave.map(AttendanceHalfLeave::from),
            short_minutes: Some(self.result.short_minutes),
            overtime_minutes: Some(self.result.overtime_minutes),
            unapproved_overtime_minutes: Some(self.result.unapproved_overtime_minutes),
            over_cap_minutes: Some(self.result.over_cap_minutes),
            exempt: Some(self.result.exempt),
            deduction_exempt: Some(self.deduction_exempt),
            excused_minutes: Some(
                self.with_absence
                    .map_or(0, |judged| judged.result.excused_minutes),
            ),
            absence_excused: Some(
                self.with_absence
                    .is_some_and(|judged| judged.result.absence_excused),
            ),
        }
    }
}

/// One week of an hours-per-week pattern while its days are read.
#[derive(Debug, Clone, Copy)]
struct OpenWeek {
    /// Its Sunday.
    start: NaiveDate,
    required: i64,
    worked: i64,
    /// Approved to be away and not at work (T-0207).
    away: i64,
    /// The last day seen on the pattern (index in the days read).
    last: usize,
    /// A day with one punch: its worked time is unknown.
    incomplete: bool,
}

/// The days `from..=to` of every employee (empty when `to < from`). Reads shifts, punches,
/// corrections, and leave + holidays through the calendar port, in the caller's transaction. The
/// days of a person read in his own time zone stop at the last day that is over in it at the
/// module's clock (q709-2); everybody else's go up to `to`, as asked.
///
/// An hours-per-week pattern is judged in the range in which its week ENDS (T-0149 F4), so the days
/// of the week before `from` are read too and left out of the result.
pub async fn compute(
    module: &Attendance,
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<Uuid, Vec<ComputedDay>>, AppError> {
    let judged = compute_judged(module, tx, employees, from, to).await?;
    Ok(judged
        .into_iter()
        .map(|(id, days)| (id, plain(days)))
        .collect())
}

/// [`compute`] with the half-day leave of each day (T-0253 S2): what payroll needs to count an absence beside a
/// leave half as half a day, and what a screen needs to show the half.
pub async fn compute_judged(
    module: &Attendance,
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<Uuid, Vec<JudgedDay>>, AppError> {
    let now = Some(module.now());
    let calendar = module.calendar.as_ref();
    compute_days_inner(
        calendar,
        tx,
        employees,
        (from, to),
        now,
        None,
        Halves::Judged,
    )
    .await
}

fn plain(days: Vec<JudgedDay>) -> Vec<ComputedDay> {
    days.into_iter().map(|judged| judged.day).collect()
}

/// The days as the MONTHLY SHEET reads them, for callers that have the calendar only. With
/// `now`, the days of a person read in his own time zone stop at the last day that is over in it
/// (`LocationZones::last_over`); without, every day up to `to` is judged (closed months).
///
/// Unlike [`compute`], a day with a half-day leave is here a whole leave day, as it was before T-0253 S2: the
/// sheet stores one status a day and no half (`time_sheet_days`), so a judged half would be confirmed as a whole
/// absence or as a day without its leave. Nothing is raised for the other half until part B of the card.
pub(crate) async fn compute_days(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    (from, to): (NaiveDate, NaiveDate),
    now: Option<DateTime<Utc>>,
) -> Result<HashMap<Uuid, Vec<ComputedDay>>, AppError> {
    let whole = Halves::WholeDay;
    let days = compute_days_inner(calendar, tx, employees, (from, to), now, None, whole).await?;
    Ok(days
        .into_iter()
        .map(|(id, days)| (id, plain(days)))
        .collect())
}

/// [`compute`] as if one more short absence were approved: `also_away` = (employee, work day, what is asked); None = the
/// days as they are. Nothing is stored; this is how a request shows what approving it changes (T-0237 slice 2).
pub(crate) async fn compute_days_as_if(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    (from, to): (NaiveDate, NaiveDate),
    now: Option<DateTime<Utc>>,
    also_away: Option<(Uuid, NaiveDate, AskedAway)>,
) -> Result<HashMap<Uuid, Vec<ComputedDay>>, AppError> {
    let judged = Halves::Judged;
    let days =
        compute_days_inner(calendar, tx, employees, (from, to), now, also_away, judged).await?;
    Ok(days
        .into_iter()
        .map(|(id, days)| (id, plain(days)))
        .collect())
}

async fn compute_days_inner(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    (from, to): (NaiveDate, NaiveDate),
    now: Option<DateTime<Utc>>,
    also_away: Option<(Uuid, NaiveDate, AskedAway)>,
    halves: Halves,
) -> Result<HashMap<Uuid, Vec<JudgedDay>>, AppError> {
    let mut out = HashMap::new();
    if to < from || employees.is_empty() {
        return Ok(out);
    }
    let read_from = week_start(from);
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let rounding = tenancy::settings::sheet_policy(tx)
        .await?
        .late_rounding_minutes;
    let book = load_book(tx).await?;
    let holidays = calendar.holidays_of(tx, &ids, read_from, to).await?;
    let leaves = calendar.approved_leave(tx, &ids, read_from, to).await?;
    let units = unit_chains(tx, employees).await?;
    let zones = LocationZones::read(tx, employees).await?;
    // Windows reach from 12 hours before the first day to 20 hours after the last day's start, in
    // a zone up to 15 hours away from Saudi time.
    let start = local_instant(read_from, chrono::NaiveTime::MIN) - Duration::days(2);
    let end = local_instant(to, chrono::NaiveTime::MIN) + Duration::days(3);
    let punches = punches_between(tx, &ids, start, end).await?;
    // T-0255: the punches outside every window that HR accepted for a day.
    let accepted = AcceptedPunches::read(tx, &ids, start, end).await?;
    let corrections = approved_corrections(tx, &ids, read_from, to).await?;
    let mut absences = crate::short_absence::approved(tx, &ids, read_from, to).await?;
    let mut whole_days = crate::short_absence::whole_days(tx, &ids, read_from, to).await?;
    if let Some((employee, day, asked)) = also_away {
        let of_day = absences.entry((employee, day)).or_default();
        of_day.push(asked.hours);
        of_day.sort_by_key(|away| away.from);
        if asked.whole_day {
            whole_days.allow(employee, day);
        }
    }
    let lateness = crate::policies::whole_lateness(tx, employees, (read_from, to)).await?;
    let overtime = crate::overtime_request::approved(tx, &ids, read_from, to).await?;
    let no_units = Vec::new();
    for employee in employees {
        let chain = units.get(&employee.id).unwrap_or(&no_units);
        let own = punches.get(&employee.id).map_or(&[][..], Vec::as_slice);
        let mut days = Vec::new();
        let mut weeks: Vec<OpenWeek> = Vec::new();
        // b415-2: the hours of a whole week are not expected of a week with a day of leave, a holiday, an
        // exempt day or a day outside his service, so it is never short. Nor is a week of which attendance may deduct some
        // days and not others (T-0284): its minutes belong to all of them.
        let mut part_weeks: BTreeSet<NaiveDate> = BTreeSet::new();
        // All seven days of the first week were his and on an hours-per-week pattern; otherwise a
        // week that began before the range is not judged (it never was).
        let first_week_ends = read_from + Duration::days(6);
        let mut first_week_whole = true;
        let last_day = now
            .and_then(|now| zones.last_over(employee.id, now))
            .map_or(to, |over| over.min(to));
        let mut date = read_from;
        while date <= last_day {
            let employed =
                employee.hire_date <= date && employee.end_date.is_none_or(|end| date <= end);
            let resolved = book.resolve(employee.id, chain, date, false);
            let plan = book.plan(&resolved, date, book.ramadan(employee.id, date));
            let (mut plan, window) = zones.day(employee.id, plan, date);
            // T-0237: his excuse policy counts the whole lateness beyond the grace, also where the pattern
            // counts only what is beyond it.
            if let Some(plan) = plan.as_mut()
                && lateness.counts(employee.id, chain, date)
            {
                plan.tolerance.late_counts_from = LateCountsFrom::PeriodStart;
            }
            let of_day = accepted.day(employee.id, date, window, own);
            let leave = day_leave(&leaves, employee.id, date, plan.as_ref());
            let leave = match halves {
                Halves::Judged => leave,
                Halves::WholeDay => DayLeave {
                    code: leave.code,
                    whole: leave.code.is_some(),
                    half: None,
                    away: None,
                },
            };
            let facts = DayFacts {
                date,
                employed,
                holiday: holidays.on(employee.id, date),
                leave: leave.whole,
                exempt: book.exempt(employee.id, date),
                plan: plan.as_ref(),
                punches: &of_day.punches,
                correction: corrections.get(&(employee.id, date)).copied(),
                away: &[],
                whole_day_away: false,
                leave_half: leave.hours(),
                accepted: &of_day.accepted,
            };
            let away: &[Away] = absences
                .get(&(employee.id, date))
                .map_or(&[][..], Vec::as_slice);
            let whole_day_away = whole_days.approved(employee.id, date);
            // Allowed for the day, not for the hours its schedule had then: the schedule of now is covered. (A week
            // of hours keeps the hours asked for: a day has none of its own.)
            let of_week = matches!(
                plan.as_ref().map(|p| &p.kind),
                Some(PlanKind::Open(open)) if open.mode == OpenMode::Weekly
            );
            let all_day;
            let away = if whole_day_away && !of_week {
                all_day = union(
                    away,
                    &[Away {
                        from: window.0,
                        to: window.1,
                    }],
                );
                &all_day
            } else {
                away
            };
            let mut result = compute_day(&facts);
            let exact_late_minutes = result.late_minutes;
            result.late_minutes = rounded_down(exact_late_minutes, rounding);
            let with_absence = (!away.is_empty()).then(|| {
                let mut judged = compute_day(&DayFacts {
                    away,
                    whole_day_away,
                    ..facts
                });
                let exact_late_minutes = judged.late_minutes;
                judged.late_minutes = rounded_down(exact_late_minutes, rounding);
                WithAbsence {
                    exact_late_minutes,
                    result: judged,
                }
            });
            let weekly = match plan.as_ref().map(|p| &p.kind) {
                Some(PlanKind::Open(open)) if open.mode == OpenMode::Weekly => Some(open),
                _ => None,
            };
            let judged = matches!(result.status, DayStatus::Present | DayStatus::Absent);
            let planned_minutes = plan
                .as_ref()
                .filter(|plan| judged && plan.work_day)
                .map_or(0, DayPlan::target_minutes);
            let deduction_exempt = book.deduction_exempt(employee.id, date);
            if result.exempt
                || deduction_exempt != book.deduction_exempt(employee.id, week_start(date))
                || matches!(
                    result.status,
                    DayStatus::NotEmployed | DayStatus::OnLeave | DayStatus::Holiday
                )
            {
                part_weeks.insert(week_start(date));
            }
            if date <= first_week_ends && (!employed || weekly.is_none()) {
                first_week_whole = false;
            }
            if let Some(open) = weekly
                && matches!(result.status, DayStatus::Present | DayStatus::NotScheduled)
                && !result.exempt
            {
                let start = week_start(date);
                let away = away_minutes(away, result.check_in, result.check_out);
                match weeks.last_mut() {
                    Some(week) if week.start == start => {
                        week.worked += result.worked_minutes;
                        week.away += away;
                        week.last = days.len();
                        week.incomplete |= result.missing_punch;
                    }
                    _ => weeks.push(OpenWeek {
                        start,
                        required: open.required_minutes,
                        worked: result.worked_minutes,
                        away,
                        last: days.len(),
                        incomplete: result.missing_punch,
                    }),
                }
            }
            days.push(JudgedDay {
                day: ComputedDay {
                    date,
                    shift_id: resolved.shift_id,
                    leave_type_code: leave.code.map(str::to_owned),
                    exact_late_minutes,
                    result,
                    with_absence,
                    overtime_requested_minutes: overtime.get(&(employee.id, date)).copied(),
                    planned_minutes,
                    deduction_exempt,
                    excuse_taken_back: whole_days.taken_back(employee.id, date),
                },
                half_leave: leave.half,
            });
            let Some(next) = date.succ_opt() else { break };
            date = next;
        }
        // A week is judged on its total when it ends inside the range (spec 07 §2.2 OPEN weekly). A
        // week with a missing punch waits for the time, like a day (F5).
        let before = usize::try_from((from - read_from).num_days()).unwrap_or(0);
        for week in weeks {
            let ends = week.start + Duration::days(6);
            let judged = ends <= last_day
                && !week.incomplete
                && !part_weeks.contains(&week.start)
                && (week.start >= from || first_week_whole);
            // Seen only before the range: the minutes belong to the week's last day.
            let index = if week.last >= before {
                week.last
            } else {
                before + usize::try_from((ends - from).num_days()).unwrap_or(0)
            };
            if judged && let Some(day) = days.get_mut(index).map(|judged| &mut judged.day) {
                let short = (week.required - week.worked).max(0);
                day.result.short_minutes = short;
                if week.away > 0 || day.with_absence.is_some() {
                    let judged = day.with_absence.get_or_insert(WithAbsence {
                        exact_late_minutes: day.exact_late_minutes,
                        result: day.result,
                    });
                    judged.result.short_minutes = (short - week.away).max(0);
                    judged.result.excused_minutes = short - judged.result.short_minutes;
                }
            }
        }
        days.drain(..before.min(days.len()));
        out.insert(employee.id, days);
    }
    Ok(out)
}

/// `minutes` rounded down to the company's step (`time.late_rounding_minutes`, 0 = not rounded).
fn rounded_down(minutes: i64, step: i64) -> i64 {
    if step > 0 {
        minutes - minutes % step
    } else {
        minutes
    }
}

/// The Saudi week (Sunday first) that holds `date`.
pub(crate) fn week_start(date: NaiveDate) -> NaiveDate {
    let back = i64::from(date.weekday().num_days_from_sunday());
    date - Duration::days(back)
}

pub(crate) async fn approved_corrections(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<(Uuid, NaiveDate), Correction>, AppError> {
    type Row = (
        Uuid,
        NaiveDate,
        Option<DateTime<Utc>>,
        Option<DateTime<Utc>>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT employee_id, work_date, check_in_at, check_out_at FROM time_corrections \
             WHERE tenant_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 \
               AND status = 'APPROVED' ORDER BY decided_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read approved corrections"))?;
    let mut map: HashMap<(Uuid, NaiveDate), Correction> = HashMap::new();
    // Later decisions win per side.
    for (employee, date, check_in, check_out) in rows {
        let entry = map.entry((employee, date)).or_default();
        entry.check_in = check_in.or(entry.check_in);
        entry.check_out = check_out.or(entry.check_out);
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_minutes_are_rounded_down_only() {
        assert_eq!(rounded_down(17, 0), 17);
        assert_eq!(rounded_down(17, 5), 15);
        assert_eq!(rounded_down(15, 15), 15);
        assert_eq!(rounded_down(14, 15), 0);
        assert_eq!(rounded_down(0, 10), 0);
    }

    #[test]
    fn months() {
        let (from, to) = parse_month("2026-02").unwrap();
        assert_eq!(from, NaiveDate::from_ymd_opt(2026, 2, 1).unwrap());
        assert_eq!(to, NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
        assert_eq!(
            parse_month("2026-12").unwrap().1,
            NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
        );
        assert!(parse_month("2026-13").is_none());
        assert!(parse_month("2026-1").is_none());
        assert!(parse_month("1999-01").is_none());
    }
}
