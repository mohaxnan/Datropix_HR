//! Punches outside every punch window (card T-0255 slice 1): kept, flagged, listed for HR, and used
//! for a day only after HR accepts them. Nothing is dropped.
//!
//! - The flag is never stored. A punch is "outside" when no day of the employee has it in a window:
//!   it is in no day's punch window at all (`OUTSIDE_DAY`: between two days), or it is in a day's
//!   window but after the check-in window closed and before the check-out window opens
//!   (`BETWEEN_WINDOWS`: only patterns with both limits have such hours). The schedule of the day
//!   decides ([`crate::compute::window_place`]), so a wider window or another roster clears the flag
//!   by itself. The windows are read as the judged day reads them, approved short absences included:
//!   a punch the day uses is never listed. A window of a day off does not hide a punch that is
//!   between the windows of a work day (a night shift before a rest day).
//! - An ACCEPTED punch stays in the list whatever the schedule says later (`reason` is then null when
//!   a window has it now), so HR can always find it and take it back.
//! - Accepting writes one `time_punch_acceptances` row (punch + work day); the punch itself is never
//!   changed. From then on [`AcceptedPunches`] gives the punch to that day's computation, where it
//!   passes the window rules ([`crate::compute::DayFacts::accepted`]). Taking the acceptance back
//!   deletes the row. Both are audited (ids and the day only) and reach a confirmed month as a
//!   difference, exactly like a punch entered by hand ([`crate::sheet::fact_changed`]).
//! - Reading needs `time.attendance.read`, accepting `time.punch.manage`, each covering the employee.

use std::borrow::Cow;
use std::collections::HashMap;

use access::{Caller, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::book::{ShiftBook, load_book, unit_chains};
use crate::compute::{Away, Punch, PunchDirection, WindowPlace, union, window_place};
use crate::half_leave::day_leave;
use crate::punches::PunchSource;
use crate::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use crate::zones::LocationZones;
use crate::{
    ATTENDANCE_READ, AbsenceCalendar, Attendance, LeaveSpan, PUNCH_MANAGE, ensure_setup,
    field_error, invalid, query_failed, require_on_employee,
};

pub const PUNCH_ACCEPT: Action = Action::new("time.punch.accept_outside");
pub const PUNCH_UNACCEPT: Action = Action::new("time.punch.unaccept_outside");
/// Longest range of an outside-punch list (days).
pub const MAX_RANGE_DAYS: i64 = 31;
/// The days before a punch's local date whose windows can reach it (and one day after is asked too).
const DAYS_AROUND: i64 = 2;

/// Why a punch is outside every window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OutsidePunchReason {
    /// In no day's punch window (between two days).
    OutsideDay,
    /// In the day's window, after the check-in window closed and before the check-out window opens.
    BetweenWindows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OutsidePunchState {
    /// Waiting for HR: not used for any day.
    Open,
    /// Accepted by HR: used for `work_date`.
    Accepted,
}

/// A punch outside every punch window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsidePunch {
    pub punch_id: Uuid,
    pub employee_id: Uuid,
    pub punched_at: Timestamp,
    pub direction: PunchDirection,
    pub source: PunchSource,
    /// The day it is shown on: the day it was accepted for, else the day whose windows it is between,
    /// else its local date for the employee.
    pub work_date: CivilDate,
    /// Null only on an ACCEPTED punch that a window has by now (the pattern or the roster changed
    /// after it was accepted): it still counts for `work_date` until the acceptance is taken back.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<OutsidePunchReason>,
    pub state: OutsidePunchState,
    /// The days it can be accepted for: its local date for the employee, and the day before (a
    /// night shift, a late check-out).
    pub accept_for: Vec<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accepted_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accepted_by_membership_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsidePunchPage {
    pub items: Vec<OutsidePunch>,
    pub page: PageInfo,
}

/// Which outside punches to list.
#[derive(Debug, Clone, Copy)]
pub struct OutsidePunchFilter {
    /// One employee; none = everybody the caller's `time.attendance.read` covers.
    pub employee_id: Option<Uuid>,
    pub from: CivilDate,
    pub to: CivilDate,
    pub state: Option<OutsidePunchState>,
}

/// Accepting a punch for a work day.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OutsidePunchAcceptInput {
    /// One of `accept_for`; omit = the day the punch is shown on.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub work_date: Option<CivilDate>,
}

// --- the accepted punches of a computation ----------------------------------------------------------

/// The punches HR accepted, per employee: (work day, punch), oldest first.
#[derive(Debug, Clone, Default)]
pub(crate) struct AcceptedPunches {
    by_employee: HashMap<Uuid, Vec<(NaiveDate, Punch)>>,
}

/// The punches one day is computed from.
#[derive(Debug, Clone)]
pub(crate) struct DayPunches<'a> {
    /// Oldest first: the punches in the day's window, without those accepted for another day, with
    /// those accepted for this day.
    pub punches: Cow<'a, [Punch]>,
    /// The instants accepted for this day ([`crate::compute::DayFacts::accepted`]).
    pub accepted: Vec<DateTime<Utc>>,
}

impl AcceptedPunches {
    /// The acceptances of the punches of `employees` between two instants.
    pub(crate) async fn read(
        tx: &mut TenantTx,
        employees: &[Uuid],
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Self, AppError> {
        let rows: Vec<(Uuid, NaiveDate, DateTime<Utc>, String)> = sqlx::query_as(
            "SELECT p.employee_id, a.work_date, p.punched_at, p.direction \
               FROM time_punch_acceptances a \
               JOIN time_punches p ON p.tenant_id = a.tenant_id AND p.id = a.punch_id \
              WHERE a.tenant_id = $1 AND p.employee_id = ANY($2) AND p.punched_at >= $3 AND p.punched_at < $4 \
              ORDER BY p.employee_id, p.punched_at",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employees)
        .bind(start)
        .bind(end)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read accepted punches"))?;
        let mut by_employee: HashMap<Uuid, Vec<(NaiveDate, Punch)>> = HashMap::new();
        for (employee, day, at, direction) in rows {
            if let Some(direction) = PunchDirection::from_db(&direction) {
                by_employee
                    .entry(employee)
                    .or_default()
                    .push((day, Punch { at, direction }));
            }
        }
        Ok(AcceptedPunches { by_employee })
    }

    /// The punches of the employee's day `date` with punch window `window`, out of `own` (all his
    /// punches around it, oldest first). Without an acceptance this is the slice inside the window,
    /// exactly as before T-0255.
    pub(crate) fn day<'a>(
        &self,
        employee: Uuid,
        date: NaiveDate,
        window: (DateTime<Utc>, DateTime<Utc>),
        own: &'a [Punch],
    ) -> DayPunches<'a> {
        let first = own.partition_point(|punch| punch.at < window.0);
        let last = own.partition_point(|punch| punch.at < window.1).max(first);
        let inside = &own[first..last];
        let Some(rows) = self.by_employee.get(&employee).filter(|r| !r.is_empty()) else {
            return DayPunches {
                punches: Cow::Borrowed(inside),
                accepted: Vec::new(),
            };
        };
        let elsewhere = |punch: &Punch| rows.iter().any(|(day, a)| *day != date && a == punch);
        let mut punches: Vec<Punch> = inside
            .iter()
            .filter(|punch| !elsewhere(punch))
            .copied()
            .collect();
        let mut accepted = Vec::new();
        for (_, punch) in rows.iter().filter(|(day, _)| *day == date) {
            accepted.push(punch.at);
            if !punches.contains(punch) {
                punches.push(*punch);
            }
        }
        punches.sort_by_key(|punch| punch.at);
        DayPunches {
            punches: Cow::Owned(punches),
            accepted,
        }
    }
}

// --- which punches are outside ----------------------------------------------------------------------

/// A stored punch as this module reads it.
#[derive(Debug, Clone)]
struct Stored {
    id: Uuid,
    employee_id: Uuid,
    at: DateTime<Utc>,
    direction: PunchDirection,
    source: PunchSource,
    /// (work day, when, who) of its acceptance.
    acceptance: Option<(NaiveDate, DateTime<Utc>, Uuid)>,
}

type StoredRow = (
    Uuid,
    Uuid,
    DateTime<Utc>,
    String,
    String,
    Option<NaiveDate>,
    Option<DateTime<Utc>>,
    Option<Uuid>,
);

macro_rules! stored_columns {
    () => {
        "SELECT p.id, p.employee_id, p.punched_at, p.direction, p.source, a.work_date, a.created_at, \
                a.accepted_by_membership_id \
           FROM time_punches p \
           LEFT JOIN time_punch_acceptances a ON a.tenant_id = p.tenant_id AND a.punch_id = p.id "
    };
}

fn to_stored(row: StoredRow) -> Result<Stored, AppError> {
    let (id, employee_id, at, direction, source, day, accepted_at, accepted_by) = row;
    Ok(Stored {
        id,
        employee_id,
        at,
        direction: PunchDirection::from_db(&direction).ok_or_else(AppError::internal)?,
        source: PunchSource::from_db(&source).ok_or_else(AppError::internal)?,
        acceptance: match (day, accepted_at, accepted_by) {
            (Some(day), Some(at), Some(by)) => Some((day, at, by)),
            _ => None,
        },
    })
}

async fn stored_between(
    tx: &mut TenantTx,
    employees: &[Uuid],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Vec<Stored>, AppError> {
    let rows: Vec<StoredRow> = sqlx::query_as(concat!(
        stored_columns!(),
        "WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) AND p.punched_at >= $3 AND p.punched_at < $4 \
         ORDER BY p.punched_at, p.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(start)
    .bind(end)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read punches with acceptances"))?;
    rows.into_iter().map(to_stored).collect()
}

async fn stored_one(tx: &mut TenantTx, punch_id: Uuid) -> Result<Option<Stored>, AppError> {
    let row: Option<StoredRow> = sqlx::query_as(concat!(
        stored_columns!(),
        "WHERE p.tenant_id = $1 AND p.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(punch_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read punch with acceptance"))?;
    row.map(to_stored).transpose()
}

/// What the schedule says about the punches of some employees.
struct Schedule {
    book: ShiftBook,
    units: HashMap<Uuid, Vec<Uuid>>,
    zones: LocationZones,
    /// The approved short absences per (employee, work day): they move the windows of that day.
    absences: HashMap<(Uuid, NaiveDate), Vec<Away>>,
    /// The approved leave: the hours of a half-day leave move the windows of its day the same way (T-0253 S2).
    leaves: Vec<LeaveSpan>,
}

impl Schedule {
    /// The schedule of `employees` for punches whose local date is in `from..=to` (the days around
    /// them are read too).
    async fn read(
        tx: &mut TenantTx,
        calendar: &dyn AbsenceCalendar,
        employees: &[EmployeeFacts],
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Self, AppError> {
        let ids: Vec<Uuid> = employees.iter().map(|employee| employee.id).collect();
        let reach = Duration::days(DAYS_AROUND);
        let (first, last) = (from - reach, to + reach);
        let mut leaves = calendar.approved_leave(tx, &ids, first, last).await?;
        // Only a half moves a window; a whole leave day changes nothing here.
        leaves.retain(|leave| leave.half.is_some());
        Ok(Schedule {
            book: load_book(tx).await?,
            units: unit_chains(tx, employees).await?,
            zones: LocationZones::read(tx, employees).await?,
            absences: crate::short_absence::approved(tx, &ids, first, last).await?,
            leaves,
        })
    }

    /// Why the punch at `at` is outside every window of the employee, and the day it is shown on;
    /// none when a day has it in a window. The days around the punch are asked: a window reaches at
    /// most 12 hours before its day and 20 hours after its first start.
    fn outside(
        &self,
        employee: Uuid,
        at: DateTime<Utc>,
    ) -> Option<(NaiveDate, OutsidePunchReason)> {
        let local = self.zones.local_date(employee, at);
        let chain = self.units.get(&employee).map_or(&[][..], Vec::as_slice);
        let mut places = Vec::with_capacity(4);
        for date in (local - Duration::days(DAYS_AROUND)).iter_days().take(4) {
            let resolved = self.book.resolve(employee, chain, date, false);
            let plan = self
                .book
                .plan(&resolved, date, self.book.ramadan(employee, date));
            let (plan, window) = self.zones.day(employee, plan, date);
            let away = self
                .absences
                .get(&(employee, date))
                .map_or(&[][..], Vec::as_slice);
            let work_day = plan.as_ref().is_some_and(|plan| plan.work_day);
            // As the judged day reads them: the hours of a half-day leave beside the short absences.
            let leave = day_leave(&self.leaves, employee, date, plan.as_ref());
            let with_leave;
            let away = if leave.away.is_some() {
                with_leave = union(away, leave.hours());
                &with_leave
            } else {
                away
            };
            let place = window_place(plan.as_ref(), date, window, away, at);
            places.push((date, work_day, place));
        }
        outside_of(&places, local)
    }

    /// The outside punch of `stored`, when it is one. An accepted punch always is: it stays listed
    /// (without a reason) when a later change of the schedule put it inside a window.
    fn view(&self, stored: &Stored) -> Option<OutsidePunch> {
        let outside = self.outside(stored.employee_id, stored.at);
        let local = self.zones.local_date(stored.employee_id, stored.at);
        let (shown_on, reason) = match (outside, stored.acceptance) {
            (Some((day, reason)), _) => (day, Some(reason)),
            (None, Some((day, ..))) => (day, None),
            (None, None) => return None,
        };
        let accept_for = [local.pred_opt(), Some(local)]
            .into_iter()
            .flatten()
            .map(CivilDate::from_naive)
            .collect();
        Some(OutsidePunch {
            punch_id: stored.id,
            employee_id: stored.employee_id,
            punched_at: Timestamp::from_datetime(stored.at),
            direction: stored.direction,
            source: stored.source,
            work_date: CivilDate::from_naive(stored.acceptance.map_or(shown_on, |(day, ..)| day)),
            reason,
            state: if stored.acceptance.is_some() {
                OutsidePunchState::Accepted
            } else {
                OutsidePunchState::Open
            },
            accept_for,
            accepted_at: stored
                .acceptance
                .map(|(_, at, _)| Timestamp::from_datetime(at)),
            accepted_by_membership_id: stored.acceptance.map(|(.., by)| by),
        })
    }
}

/// Whether a punch is outside every window, from where it stands on each day around it
/// (`places`: day, work day?, place; oldest day first), and the day it is shown on. `local` is its
/// local date.
fn outside_of(
    places: &[(NaiveDate, bool, WindowPlace)],
    local: NaiveDate,
) -> Option<(NaiveDate, OutsidePunchReason)> {
    // A work day has it in a check-in or check-out window: it is used there.
    if places
        .iter()
        .any(|(_, work_day, place)| *work_day && *place == WindowPlace::Inside)
    {
        return None;
    }
    // Between the windows of a work day: that day asks for it, also when a day off has it in its
    // calendar day (02:00 of a night shift whose next day is a rest day). A day off has no check-in
    // or check-out window of its own.
    if let Some((date, ..)) = places
        .iter()
        .find(|(_, _, place)| *place == WindowPlace::BetweenWindows)
    {
        return Some((*date, OutsidePunchReason::BetweenWindows));
    }
    if places
        .iter()
        .any(|(_, _, place)| *place == WindowPlace::Inside)
    {
        // Only a day off has it: work on a rest day, read by that day.
        return None;
    }
    Some((local, OutsidePunchReason::OutsideDay))
}

// --- services ---------------------------------------------------------------------------------------

/// Needs `time.attendance.read`: covering the employee of the filter (404 unknown, 403 out of reach),
/// or, without one, the employees its scopes cover who were employed in the range. The outside
/// punches shown on a day of `from..=to` (at most 31 days), oldest first; paged.
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
    filter: &OutsidePunchFilter,
    page: &PageRequest,
) -> Result<OutsidePunchPage, AppError> {
    let (from, to) = (filter.from.as_naive(), filter.to.as_naive());
    if to < from {
        return Err(invalid("to", "BEFORE_FROM"));
    }
    if (to - from).num_days() >= MAX_RANGE_DAYS {
        return Err(invalid("to", "RANGE_TOO_LONG"));
    }
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employees = match filter.employee_id {
        Some(id) => vec![require_on_employee(&mut tx, caller, ATTENDANCE_READ, id).await?],
        None => in_reach(&mut tx, caller, from, to).await?,
    };
    ensure_setup(&mut tx).await?;
    let ids: Vec<Uuid> = employees.iter().map(|employee| employee.id).collect();
    // A punch shown on a day of the range has a local date at most one day away from it.
    let schedule = Schedule::read(
        &mut tx,
        module.calendar.as_ref(),
        &employees,
        from - Duration::days(1),
        to + Duration::days(1),
    )
    .await?;
    // A punch shown on a day of the range is at most two days away from it, in any time zone.
    let (start, end) = crate::punches::local_range(from, to);
    let stored = stored_between(
        &mut tx,
        &ids,
        start - Duration::days(3),
        end + Duration::days(3),
    )
    .await?;
    tx.commit().await?;

    let mut items: Vec<OutsidePunch> = stored
        .iter()
        .filter_map(|punch| schedule.view(punch))
        .filter(|item| (from..=to).contains(&item.work_date.as_naive()))
        .filter(|item| filter.state.is_none_or(|state| item.state == state))
        .filter(|item| after.is_none_or(|after| key_of(item) > after))
        .collect();
    items.sort_by_key(key_of);
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => {
                let (at, id) = key_of(last);
                PageInfo::more(format!("{}_{}", at.timestamp_micros(), id.simple()))
                    .map_err(|_| AppError::internal())?
            }
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(OutsidePunchPage { items, page })
}

fn key_of(item: &OutsidePunch) -> (DateTime<Utc>, Uuid) {
    (item.punched_at.as_datetime(), item.punch_id)
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let micros: i64 = micros.parse().map_err(|_| bad())?;
    let at = DateTime::from_timestamp_micros(micros).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// The employees employed in `from..=to` whom the caller's `time.attendance.read` covers (403 when
/// he holds it nowhere).
async fn in_reach(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<EmployeeFacts>, AppError> {
    let grants = caller.grants(tx, ATTENDANCE_READ).await?;
    let mut employees = people::directory::employees_employed_between(tx, from, to).await?;
    if grants.has_all() {
        return Ok(employees);
    }
    let ids: Vec<Uuid> = employees.iter().map(|employee| employee.id).collect();
    let mut subjects = people::directory::subjects_of(tx, &ids).await?;
    employees.retain(|employee| {
        subjects
            .remove(&employee.id)
            .is_some_and(|subject| grants.covers(&caller.principal, &Target::Subject(subject)))
    });
    Ok(employees)
}

fn conflict(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

fn already_accepted() -> AppError {
    conflict(
        "punch_id",
        "ALREADY_ACCEPTED",
        "This punch is already accepted.",
    )
}

/// The punch and its employee for a decision: 403 without `time.punch.manage` anywhere, 404 for an
/// unknown punch, then the scope of the employee.
async fn punch_for_decision(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    punch_id: Uuid,
) -> Result<(Stored, EmployeeFacts), AppError> {
    caller.grants(tx, PUNCH_MANAGE).await?;
    let stored = stored_one(tx, punch_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let employee = require_on_employee(tx, caller, PUNCH_MANAGE, stored.employee_id).await?;
    Ok((stored, employee))
}

/// Needs `time.punch.manage` covering the punch's employee. Accepts a punch that is outside every
/// window for one work day (`accept_for`; default the day it is shown on): from then on that day is
/// computed with it. 404 unknown punch; 409 `ALREADY_ACCEPTED`, or `INSIDE_WINDOW` when a day has it
/// in a window (nothing to accept); 400 `NOT_A_DAY_OF_THE_PUNCH`. A confirmed month gets a
/// difference. Audited.
pub async fn accept(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    punch_id: Uuid,
    input: &OutsidePunchAcceptInput,
) -> Result<OutsidePunch, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (stored, employee) = punch_for_decision(&mut tx, caller, punch_id).await?;
    if stored.acceptance.is_some() {
        return Err(already_accepted());
    }
    // Its local date is within a day of the Saudi date of the instant, in any time zone.
    let around = crate::compute::local_date(stored.at);
    let schedule = Schedule::read(
        &mut tx,
        module.calendar.as_ref(),
        std::slice::from_ref(&employee),
        around - Duration::days(1),
        around + Duration::days(1),
    )
    .await?;
    let Some(open) = schedule.view(&stored) else {
        return Err(conflict(
            "punch_id",
            "INSIDE_WINDOW",
            "This punch is inside a punch window.",
        ));
    };
    let work_date = input.work_date.unwrap_or(open.work_date);
    if !open.accept_for.contains(&work_date) {
        return Err(invalid("work_date", "NOT_A_DAY_OF_THE_PUNCH"));
    }
    let day = work_date.as_naive();
    // Two requests at once: the unique key lets one in, the other reads as already accepted.
    let accepted_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "INSERT INTO time_punch_acceptances (tenant_id, punch_id, work_date, accepted_by_membership_id) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (tenant_id, punch_id) DO NOTHING RETURNING created_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(punch_id)
    .bind(day)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("accept outside punch"))?;
    let Some(accepted_at) = accepted_at else {
        return Err(already_accepted());
    };
    decided(module, &mut tx, caller, meta, true, &stored, day).await?;
    tx.commit().await?;
    Ok(OutsidePunch {
        work_date,
        state: OutsidePunchState::Accepted,
        accepted_at: Some(Timestamp::from_datetime(accepted_at)),
        accepted_by_membership_id: Some(caller.principal.membership_id),
        ..open
    })
}

/// Needs `time.punch.manage` covering the punch's employee. Takes the acceptance back: the punch
/// waits again and its day is computed without it. 404 for an unknown punch or one that is not
/// accepted. A confirmed month gets a difference. Audited.
pub async fn unaccept(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    punch_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (stored, _) = punch_for_decision(&mut tx, caller, punch_id).await?;
    let Some((day, ..)) = stored.acceptance else {
        return Err(AppError::not_found());
    };
    let deleted =
        sqlx::query("DELETE FROM time_punch_acceptances WHERE tenant_id = $1 AND punch_id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(punch_id)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("take back outside punch acceptance"))?
            .rows_affected();
    if deleted == 0 {
        // Somebody took it back at the same moment: nothing changed here, nothing to audit.
        return Err(AppError::not_found());
    }
    decided(module, &mut tx, caller, meta, false, &stored, day).await?;
    tx.commit().await?;
    Ok(())
}

/// After a decision on a punch for work day `day`: the confirmed days it changes become
/// differences, and the audit entry (ids, the instant and the day; never a text).
async fn decided(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    accepting: bool,
    stored: &Stored,
    day: NaiveDate,
) -> Result<(), AppError> {
    fact_changed(
        module.calendar.as_ref(),
        tx,
        &[FactDays::of_punch(stored.employee_id, day)],
        SheetDifferenceCause::Punch,
    )
    .await?;
    let facts = json!({
        "employee_id": stored.employee_id, "punched_at": Timestamp::from_datetime(stored.at),
        "direction": stored.direction.db_value(), "work_date": CivilDate::from_naive(day),
    });
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: if accepting {
                PUNCH_ACCEPT
            } else {
                PUNCH_UNACCEPT
            },
            entity_type: "time_punch",
            entity_id: Some(stored.id),
            before: (!accepting).then(|| facts.clone()),
            after: accepting.then_some(facts),
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::NaiveTime;

    use super::*;
    use crate::compute::local_instant;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
    }

    fn punch(d: u32, hour: u32, direction: PunchDirection) -> Punch {
        Punch {
            at: local_instant(day(d), NaiveTime::from_hms_opt(hour, 0, 0).unwrap()),
            direction,
        }
    }

    fn window(d: u32, from: u32, to: u32) -> (DateTime<Utc>, DateTime<Utc>) {
        (
            punch(d, from, PunchDirection::In).at,
            punch(d, to, PunchDirection::In).at,
        )
    }

    #[test]
    fn without_an_acceptance_a_day_has_the_punches_of_its_window() {
        let employee = Uuid::from_u128(1);
        let own = [
            punch(1, 2, PunchDirection::Out),
            punch(1, 8, PunchDirection::In),
            punch(1, 17, PunchDirection::Out),
            punch(2, 8, PunchDirection::In),
        ];
        let of_day = AcceptedPunches::default().day(employee, day(1), window(1, 4, 23), &own);
        assert!(matches!(of_day.punches, Cow::Borrowed(_)));
        assert_eq!(of_day.punches.as_ref(), &own[1..3]);
        assert!(of_day.accepted.is_empty());
    }

    #[test]
    fn an_accepted_punch_joins_its_day_and_leaves_any_other() {
        let employee = Uuid::from_u128(1);
        let late_out = punch(2, 2, PunchDirection::Out);
        let between = punch(2, 14, PunchDirection::Out);
        let own = [
            punch(1, 8, PunchDirection::In),
            late_out,
            punch(2, 8, PunchDirection::In),
            between,
            punch(2, 17, PunchDirection::Out),
        ];
        let accepted = AcceptedPunches {
            // 02:00 of the 2nd counts for the 1st; 14:00 of the 2nd for the 1st too (HR's choice).
            by_employee: HashMap::from([(employee, vec![(day(1), late_out), (day(1), between)])]),
        };
        let first = accepted.day(employee, day(1), window(1, 4, 23), &own);
        assert_eq!(
            first.punches.as_ref(),
            &[own[0], late_out, between][..],
            "outside the window, still of the day"
        );
        assert_eq!(first.accepted, vec![late_out.at, between.at]);
        // The 2nd has 14:00 in its window, but it was accepted for the 1st.
        let second = accepted.day(employee, day(2), window(2, 4, 23), &own);
        assert_eq!(second.punches.as_ref(), &[own[2], own[4]][..]);
        assert!(second.accepted.is_empty());
        // Somebody else is not touched.
        let other = accepted.day(Uuid::from_u128(2), day(2), window(2, 4, 23), &own);
        assert!(matches!(other.punches, Cow::Borrowed(_)));
    }

    /// q877-1: the window of a day off never hides a punch between the windows of a work day.
    #[test]
    fn a_work_days_windows_win_over_a_day_off() {
        use WindowPlace::{BetweenWindows, Inside, OutsideDay};
        let between = Some((day(5), OutsidePunchReason::BetweenWindows));
        // 02:00 of the 6th: between the windows of the night shift of the 5th, and in the calendar
        // day of the 6th, a rest day.
        let night_before_rest = [
            (day(4), true, OutsideDay),
            (day(5), true, BetweenWindows),
            (day(6), false, Inside),
            (day(7), true, OutsideDay),
        ];
        assert_eq!(outside_of(&night_before_rest, day(6)), between);
        // The next day is a work day that has it in a window: used there, not outside.
        let used = [(day(5), true, BetweenWindows), (day(6), true, Inside)];
        assert_eq!(outside_of(&used, day(6)), None);
        // Only a rest day has it: work on a rest day, as before.
        let rest_day_work = [(day(5), true, OutsideDay), (day(6), false, Inside)];
        assert_eq!(outside_of(&rest_day_work, day(6)), None);
        // Nobody has it.
        let nowhere = [(day(5), true, OutsideDay), (day(6), true, OutsideDay)];
        assert_eq!(
            outside_of(&nowhere, day(6)),
            Some((day(6), OutsidePunchReason::OutsideDay))
        );
        assert_eq!(
            outside_of(&[(day(5), true, BetweenWindows)], day(6)),
            between
        );
    }

    #[test]
    fn the_cursor_is_the_instant_and_the_punch() {
        let id = Uuid::from_u128(9);
        let at = punch(1, 8, PunchDirection::In).at;
        let cursor = format!("{}_{}", at.timestamp_micros(), id.simple());
        assert_eq!(decode_cursor(&cursor).unwrap(), (at, id));
        assert!(decode_cursor("nonsense").is_err());
        assert!(decode_cursor("12_zz").is_err());
    }
}
