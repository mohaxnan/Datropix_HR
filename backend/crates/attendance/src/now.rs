//! Where one employee is at this moment (T-0210, the first page of his file). The judged day
//! ([`crate::report`]) ends yesterday; today is still running, so a missing check-in becomes an
//! absence only when the working hours are over.
//!
//! "Today" is the employee's own calendar day: the Saudi one, or the one of his work location's
//! time zone (`crate::zones`). After his midnight a night shift that began yesterday no longer
//! counts here.

use access::Caller;
use chrono::{DateTime, Duration, Utc};
use kernel::{AppError, Timestamp};
use serde::Serialize;
use uuid::Uuid;

use crate::book::{load_book, unit_chains};
use crate::compute::{Away, DayFacts, DayResult, DayStatus, Punch, PunchDirection, compute_day};
use crate::half_leave::day_leave;
use crate::outside::AcceptedPunches;
use crate::punches::punches_between;
use crate::report::approved_corrections;
use crate::zones::LocationZones;
use crate::{ATTENDANCE_READ, Attendance, ensure_setup, require_on_employee};

/// Where an employee is today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PresenceStatus {
    /// Checked in and not out again, also on a day off.
    AtWork,
    /// Was at work today and checked out.
    CheckedOut,
    /// A work day without a check-in, and the working hours are not over.
    NotCheckedIn,
    /// The working hours are over without a check-in.
    Absent,
    /// Approved leave, or an approved short absence for the whole day (T-0237).
    OnLeave,
    /// A public holiday.
    Holiday,
    /// Not a work day of his pattern.
    DayOff,
    /// No work pattern applies, or it names no days.
    NotScheduled,
    /// Does not have to check in.
    Exempt,
    /// Before the first or after the last day of employment.
    NotEmployed,
}

/// The employee's running day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttendanceNow {
    pub status: PresenceStatus,
    pub check_in: Option<Timestamp>,
    pub check_out: Option<Timestamp>,
    /// Scheduled start and end of a work day with fixed hours.
    pub shift_start: Option<Timestamp>,
    pub shift_end: Option<Timestamp>,
}

/// Needs `time.attendance.read` covering the employee.
pub async fn of_employee(
    module: &Attendance,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<AttendanceNow, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, ATTENDANCE_READ, employee_id).await?;
    ensure_setup(&mut tx).await?;
    let ids = [employee_id];
    let zones = LocationZones::of(&mut tx, &ids).await?;
    let today = zones.local_date(employee_id, module.now());
    let book = load_book(&mut tx).await?;
    let holidays = module
        .calendar
        .holidays_of(&mut tx, &ids, today, today)
        .await?;
    let leaves = module
        .calendar
        .approved_leave(&mut tx, &ids, today, today)
        .await?;
    let mut units = unit_chains(&mut tx, std::slice::from_ref(&employee)).await?;
    let midnight = zones.midnight(employee_id, today);
    let punches = punches_between(
        &mut tx,
        &ids,
        midnight - Duration::days(1),
        midnight + Duration::days(2),
    )
    .await?
    .remove(&employee_id)
    .unwrap_or_default();
    let accepted = AcceptedPunches::read(
        &mut tx,
        &ids,
        midnight - Duration::days(1),
        midnight + Duration::days(2),
    )
    .await?;
    let corrections = approved_corrections(&mut tx, &ids, today, today).await?;
    // T-0255: an approved short absence moves the check-in and check-out windows of the day, so the punch
    // he comes back with is read as his check-in here as it is on the sheet.
    let mut absences = crate::short_absence::approved(&mut tx, &ids, today, today).await?;
    let away = absences.remove(&(employee_id, today)).unwrap_or_default();
    let allowed = crate::short_absence::whole_days(&mut tx, &ids, today, today)
        .await?
        .approved(employee_id, today);
    tx.commit().await?;

    let chain = units.remove(&employee_id).unwrap_or_default();
    let resolved = book.resolve(employee_id, &chain, today, false);
    let plan = book.plan(&resolved, today, book.ramadan(employee_id, today));
    let (plan, window) = zones.day(employee_id, plan, today);
    // T-0255: with the punches HR accepted for today, without those accepted for another day.
    let of_day = accepted.day(employee_id, today, window, &punches);
    let punches: &[Punch] = &of_day.punches;
    // T-0253 S2: on a half-day leave the day is judged on its other half.
    let leave = day_leave(&leaves, employee_id, today, plan.as_ref());
    let result = compute_day(&DayFacts {
        date: today,
        employed: employee.hire_date <= today && employee.end_date.is_none_or(|end| today <= end),
        holiday: holidays.on(employee_id, today),
        leave: leave.whole,
        exempt: book.exempt(employee_id, today),
        plan: plan.as_ref(),
        punches,
        correction: corrections.get(&(employee_id, today)).copied(),
        away: &away,
        whole_day_away: allowed,
        leave_half: leave.hours(),
        accepted: &of_day.accepted,
    });
    let shift = plan
        .as_ref()
        .filter(|plan| plan.work_day)
        .and_then(|plan| plan.bounds(today));
    let status = status_of(&result, punches, shift.map(|(_, end)| end), module.now());
    let status = in_leave_half(status, leave.away, module.now());
    let status = match status {
        PresenceStatus::NotCheckedIn | PresenceStatus::Absent if allowed => PresenceStatus::OnLeave,
        status => status,
    };
    Ok(AttendanceNow {
        status,
        check_in: result.check_in.map(Timestamp::from_datetime),
        check_out: result
            .check_out
            .filter(|_| status != PresenceStatus::AtWork)
            .map(Timestamp::from_datetime),
        shift_start: shift.map(|(start, _)| Timestamp::from_datetime(start)),
        shift_end: shift.map(|(_, end)| Timestamp::from_datetime(end)),
    })
}

fn status_of(
    day: &DayResult,
    punches: &[Punch],
    shift_end: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> PresenceStatus {
    let seen = !punches.is_empty() || day.check_in.is_some() || day.check_out.is_some();
    match day.status {
        DayStatus::NotEmployed => PresenceStatus::NotEmployed,
        DayStatus::OnLeave => PresenceStatus::OnLeave,
        _ if seen && still_in(day, punches) => PresenceStatus::AtWork,
        _ if seen => PresenceStatus::CheckedOut,
        DayStatus::Holiday => PresenceStatus::Holiday,
        DayStatus::Weekend => PresenceStatus::DayOff,
        DayStatus::NotScheduled if day.exempt => PresenceStatus::Exempt,
        DayStatus::NotScheduled => PresenceStatus::NotScheduled,
        DayStatus::Present | DayStatus::Absent if shift_end.is_some_and(|end| now >= end) => {
            PresenceStatus::Absent
        }
        DayStatus::Present | DayStatus::Absent => PresenceStatus::NotCheckedIn,
    }
}

/// T-0253 S2: inside the hours of his half-day leave a person who is not at work is on leave: not "not checked in"
/// before a first half ends, not "checked out" or "absent" after a second half began. Outside them the day's own
/// status stands (after the shift, a person who never came for his other half is absent).
fn in_leave_half(
    status: PresenceStatus,
    leave_half: Option<Away>,
    now: DateTime<Utc>,
) -> PresenceStatus {
    let not_at_work = matches!(
        status,
        PresenceStatus::NotCheckedIn | PresenceStatus::CheckedOut | PresenceStatus::Absent
    );
    match leave_half {
        Some(half) if not_at_work && half.from <= now && now < half.to => PresenceStatus::OnLeave,
        _ => status,
    }
}

/// The last punch tells. A device that only ever sends IN is read as in, out, as the judged day does.
fn still_in(day: &DayResult, punches: &[Punch]) -> bool {
    let Some(last) = punches.last() else {
        // Only an approved correction gave the times.
        return day.check_out.is_none();
    };
    last.direction == PunchDirection::In
        && (punches.len() == 1 || punches.iter().any(|p| p.direction == PunchDirection::Out))
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, NaiveTime};

    use super::*;
    use crate::compute::{ShiftRule, local_instant};

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 13).unwrap()
    }

    fn at(hour: u32) -> DateTime<Utc> {
        local_instant(day(), NaiveTime::from_hms_opt(hour, 0, 0).unwrap())
    }

    fn punch(hour: u32, direction: PunchDirection) -> Punch {
        Punch {
            at: at(hour),
            direction,
        }
    }

    /// The status at `hour` o'clock on a work day from 08:00 to 17:00.
    fn status(punches: &[Punch], hour: u32) -> PresenceStatus {
        let rule = ShiftRule::single(
            NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
            NaiveTime::from_hms_opt(17, 0, 0).unwrap(),
            15,
            vec![1, 2, 3, 4, 5, 6, 7],
        );
        let plan = rule.plan(day(), false);
        let result = compute_day(&DayFacts {
            date: day(),
            employed: true,
            holiday: false,
            leave: false,
            exempt: false,
            plan: Some(&plan),
            punches,
            correction: None,
            away: &[],
            whole_day_away: false,
            leave_half: &[],
            accepted: &[],
        });
        status_of(&result, punches, Some(at(17)), at(hour))
    }

    #[test]
    fn inside_his_leave_half_a_person_who_is_not_at_work_is_on_leave() {
        // A leave half from 13:00 to 17:00, read on the hour.
        let half = Some(Away {
            from: at(13),
            to: at(17),
        });
        use PresenceStatus::{Absent, AtWork, CheckedOut, Holiday, NotCheckedIn, OnLeave};
        for (status, hour, shown) in [
            // The morning is his to work: nothing changes before the leave half.
            (NotCheckedIn, 9, NotCheckedIn),
            (AtWork, 9, AtWork),
            (CheckedOut, 12, CheckedOut),
            // Inside it: on leave, unless he is at work.
            (CheckedOut, 13, OnLeave),
            (NotCheckedIn, 14, OnLeave),
            (AtWork, 14, AtWork),
            (Holiday, 14, Holiday),
            // After it the day's own status stands: he never came for the morning.
            (Absent, 17, Absent),
        ] {
            assert_eq!(
                in_leave_half(status, half, at(hour)),
                shown,
                "{status:?} {hour}"
            );
        }
        assert_eq!(in_leave_half(NotCheckedIn, None, at(14)), NotCheckedIn);
    }

    #[test]
    fn a_missing_check_in_is_an_absence_only_after_the_working_hours() {
        assert_eq!(status(&[], 7), PresenceStatus::NotCheckedIn);
        assert_eq!(status(&[], 16), PresenceStatus::NotCheckedIn);
        assert_eq!(status(&[], 17), PresenceStatus::Absent);
    }

    #[test]
    fn the_last_punch_tells_whether_he_is_still_there() {
        use PunchDirection::{In, Out};
        assert_eq!(status(&[punch(8, In)], 9), PresenceStatus::AtWork);
        assert_eq!(
            status(&[punch(8, In), punch(12, Out)], 12),
            PresenceStatus::CheckedOut
        );
        let back = [punch(8, In), punch(12, Out), punch(13, In)];
        assert_eq!(status(&back, 14), PresenceStatus::AtWork);
        assert_eq!(
            status(&[punch(8, In), punch(17, In)], 18),
            PresenceStatus::CheckedOut
        );
    }
}
