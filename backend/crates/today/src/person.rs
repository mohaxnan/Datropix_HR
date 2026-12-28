//! The first page of one person's file (T-0210): where he is today, his job, what is missing, what
//! ends soon, and the requests and tasks that wait.
//!
//! The page needs `people.employee.read` for the whole company, like the file it opens. Every other
//! part needs the right its own screen needs, on this person: without it the part is CLOSED, is
//! empty and does not tell whether something is there. Each part is read in its own transaction, so
//! one that fails is FAILED and the rest of the page stays.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use access::{Caller, Subject, Target};
use attendance::Attendance;
use attendance::now::{AttendanceNow, PresenceStatus};
use chrono::{DateTime, Days, NaiveDate, Utc};
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, Timestamp};
use leave::absences::Absence;
use people::employees::EmployeeStatus;
use people::overview::{
    ENDING_WITHIN_DAYS, EndingItem, FileGap, OverviewContract, OverviewFacts, OverviewName,
    OverviewNextChange,
};
use serde::Serialize;
use uuid::Uuid;

use crate::Today;

/// The most requests, and the most tasks, the page shows.
pub const MAX_WAITING: u32 = 20;
/// Approved leave that begins within this many days is shown as the next one.
const NEXT_LEAVE_DAYS: u64 = 90;

/// Whether a part of the page could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OverviewPartState {
    Open,
    /// The reader has no right to it. The part is empty and tells nothing.
    Closed,
    /// It could not be loaded. The part is empty.
    Failed,
}

/// The job and who he reports to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewJob {
    pub legal_entity: OverviewName,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit: Option<OverviewName>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position: Option<OverviewName>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location: Option<OverviewName>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager: Option<EmployeeRef>,
    /// The latest contract, without pay.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub contract: Option<OverviewContract>,
    /// The next job change that waits for its date.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_change: Option<OverviewNextChange>,
}

/// Today's check-in and check-out (`time.attendance.read`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewAttendance {
    pub state: OverviewPartState,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out: Option<Timestamp>,
    /// Start and end of today's fixed working hours.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub shift_start: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub shift_end: Option<Timestamp>,
}

/// One approved leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewLeaveItem {
    pub leave_request_id: Uuid,
    /// `private` when the reader may not see the type (T-0178 R8, T-0247).
    pub leave_type_code: String,
    pub start_date: CivilDate,
    pub end_date: CivilDate,
}

/// Approved leave (`leave.request.read`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewLeave {
    pub state: OverviewPartState,
    /// The leave that covers today.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current: Option<OverviewLeaveItem>,
    /// The first one that begins within the next 90 days.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next: Option<OverviewLeaveItem>,
}

/// Where the person is today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewToday {
    /// Null when the open parts do not tell.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub status: Option<PresenceStatus>,
    pub attendance: OverviewAttendance,
    pub leave: OverviewLeave,
}

/// What the file lacks, most important first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewMissing {
    pub state: OverviewPartState,
    pub items: Vec<FileGap>,
    /// Whether emergency contact and national address were looked at (`people.personal.read`).
    pub personal: OverviewPartState,
}

/// What ends soon or has ended, soonest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewEnding {
    pub state: OverviewPartState,
    /// Days ahead that are looked at.
    pub within_days: i32,
    pub items: Vec<EndingItem>,
}

/// A request about the person that waits, without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewRequest {
    pub id: Uuid,
    pub request_type_code: String,
    pub type_name_ar: String,
    pub type_name_en: String,
    /// Sent back: the requester must correct it and send it again.
    pub returned: bool,
    pub submitted_at: Timestamp,
    /// The step that waits is past its due time.
    pub overdue: bool,
    /// Who must act now; null when a role decides or he has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waits_for: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waits_for_role_code: Option<String>,
}

/// Open requests about the person, oldest first (`approvals.request.read`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewRequests {
    pub state: OverviewPartState,
    /// At most 20.
    pub items: Vec<OverviewRequest>,
    /// There are more than the ones shown.
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OverviewTaskState {
    Open,
    InProgress,
    Waiting,
}

/// An open task about the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewTask {
    pub id: Uuid,
    pub number: String,
    pub title: String,
    /// The text key of an automatic task, as in the task list.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub title_key: Option<String>,
    pub state: OverviewTaskState,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overdue_days: Option<i32>,
    /// Null while nobody took it or when he has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee: Option<EmployeeRef>,
}

/// Open tasks about the person, newest first (`tasks.task.read`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewTasks {
    pub state: OverviewPartState,
    /// At most 20.
    pub items: Vec<OverviewTask>,
    /// There are more than the ones shown.
    pub more: bool,
}

/// The first page of a person's file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeOverview {
    /// Today (Asia/Riyadh).
    pub as_of: CivilDate,
    pub employee: EmployeeRef,
    pub status: EmployeeStatus,
    pub hire_date: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub end_date: Option<CivilDate>,
    pub job: OverviewJob,
    pub today: OverviewToday,
    pub missing: OverviewMissing,
    pub ending: OverviewEnding,
    pub requests: OverviewRequests,
    pub tasks: OverviewTasks,
}

/// The future of [`PersonTasks`].
pub type PersonTasksFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(Vec<OverviewTask>, bool), AppError>> + Send + 'a>>;

/// The open tasks about a person, as `caller` may see them; the binary wires the tasks module in
/// (this crate does not depend on another module of its own layer).
pub trait PersonTasks: Send + Sync {
    /// At most `limit` tasks and whether there are more. 403 when the caller may not read the tasks
    /// about this person.
    fn open_about<'a>(
        &'a self,
        caller: Caller<'a>,
        employee_id: Uuid,
        limit: u32,
    ) -> PersonTasksFuture<'a>;
}

/// Needs `people.employee.read` for the whole company; 404 for an unknown employee.
pub async fn overview(
    today: &Today,
    caller: &Caller<'_>,
    employee_id: Uuid,
    tasks: &dyn PersonTasks,
) -> Result<EmployeeOverview, AppError> {
    let day = today.today();
    let mut tx = today
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, people::EMPLOYEE_READ).await?;
    let facts = people::overview::facts(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let subject = people::directory::subject_of_employee(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let legal_entity = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == facts.legal_entity_id)
        .map(|(id, name_ar, name_en)| OverviewName {
            id,
            name_ar,
            name_en,
        })
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;

    // One after the other: together they would take several pool connections for one page.
    let attendance = Attendance::new(
        today.database.clone(),
        today.clock.clone(),
        Arc::new(leave::calendar::LeaveCalendar),
    );
    let (attendance_state, now) = part(
        "attendance",
        attendance::now::of_employee(&attendance, caller, employee_id).await,
    );
    let (leave_state, absences) = part(
        "leave",
        absences(today, caller, &subject, employee_id, day).await,
    );
    let absences = absences.unwrap_or_default();
    let half_day = only_half_a_day(&absences, day);
    let leave = leave_of(leave_state, absences, day);
    let (missing_state, missing) = part("missing", gaps(today, caller, employee_id, day).await);
    let (items, personal) = missing.unwrap_or((Vec::new(), missing_state));
    let (ending_state, ending) = part("ending", ending(today, caller, employee_id, day).await);
    let (requests_state, requests) = part(
        "requests",
        requests(today, caller, &subject, employee_id).await,
    );
    let (requests, more_requests) = requests.unwrap_or_default();
    let (tasks_state, tasks) = part(
        "tasks",
        tasks.open_about(*caller, employee_id, MAX_WAITING).await,
    );
    let (tasks, more_tasks) = tasks.unwrap_or_default();

    Ok(EmployeeOverview {
        as_of: CivilDate::from_naive(day),
        today: OverviewToday {
            status: status_of(&facts, day, now.as_ref(), &leave, half_day),
            attendance: OverviewAttendance {
                state: attendance_state,
                check_in: now.and_then(|now| now.check_in),
                check_out: now.and_then(|now| now.check_out),
                shift_start: now.and_then(|now| now.shift_start),
                shift_end: now.and_then(|now| now.shift_end),
            },
            leave,
        },
        missing: OverviewMissing {
            state: missing_state,
            items,
            personal,
        },
        ending: OverviewEnding {
            state: ending_state,
            within_days: ENDING_WITHIN_DAYS,
            items: ending.unwrap_or_default(),
        },
        requests: OverviewRequests {
            state: requests_state,
            items: requests,
            more: more_requests,
        },
        tasks: OverviewTasks {
            state: tasks_state,
            items: tasks,
            more: more_tasks,
        },
        status: facts.status,
        hire_date: CivilDate::from_naive(facts.hire_date),
        end_date: facts.end_date.map(CivilDate::from_naive),
        job: OverviewJob {
            legal_entity,
            org_unit: facts.org_unit,
            position: facts.position,
            work_location: facts.work_location,
            manager: facts.manager,
            contract: facts.contract,
            next_change: facts.next_change,
        },
        employee: facts.employee,
    })
}

/// 403 = the part is closed; any other error = it failed (logged by code only).
fn part<T>(name: &'static str, read: Result<T, AppError>) -> (OverviewPartState, Option<T>) {
    match read {
        Ok(value) => (OverviewPartState::Open, Some(value)),
        Err(error) if error.code == ErrorCode::Forbidden => (OverviewPartState::Closed, None),
        Err(error) => {
            tracing::warn!(part = name, code = ?error.code, "a part of the first page failed");
            (OverviewPartState::Failed, None)
        }
    }
}

async fn absences(
    today: &Today,
    caller: &Caller<'_>,
    subject: &Subject,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<Vec<Absence>, AppError> {
    let mut tx = today
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let target = Target::Subject(subject.clone());
    caller
        .require_for(&mut tx, leave::LEAVE_READ, &target)
        .await?;
    let until = day
        .checked_add_days(Days::new(NEXT_LEAVE_DAYS))
        .unwrap_or(day);
    // B12 (T-0247): she and her circle see the type; everyone else sees `private` ("Leave").
    let rows =
        leave::absences::overlapping_for(&mut tx, caller, Some(vec![employee_id]), day, until)
            .await?;
    tx.commit().await?;
    Ok(rows)
}

/// `absences` start with the earliest and overlap today or a later day.
fn leave_of(state: OverviewPartState, absences: Vec<Absence>, day: NaiveDate) -> OverviewLeave {
    let (current, next): (Vec<Absence>, Vec<Absence>) = absences
        .into_iter()
        .partition(|absence| absence.start_date.as_naive() <= day);
    let first = |absences: Vec<Absence>| {
        absences.into_iter().next().map(|a| OverviewLeaveItem {
            leave_request_id: a.leave_request_id,
            leave_type_code: a.leave_type_code,
            start_date: a.start_date,
            end_date: a.end_date,
        })
    };
    OverviewLeave {
        state,
        current: first(current),
        next: first(next),
    }
}

async fn gaps(
    today: &Today,
    caller: &Caller<'_>,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<(Vec<FileGap>, OverviewPartState), AppError> {
    let mut tx = today
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, people::EMPLOYEE_READ).await?;
    let personal = caller
        .access
        .grants(&mut tx, &caller.principal, people::PERSONAL_READ)
        .await?
        .has_all();
    let gaps = people::overview::gaps(&mut tx, employee_id, day, personal).await?;
    tx.commit().await?;
    let state = if personal {
        OverviewPartState::Open
    } else {
        OverviewPartState::Closed
    };
    Ok((gaps, state))
}

async fn ending(
    today: &Today,
    caller: &Caller<'_>,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<Vec<EndingItem>, AppError> {
    let mut tx = today
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, people::EMPLOYEE_READ).await?;
    let items = people::overview::ending(&mut tx, employee_id, day).await?;
    tx.commit().await?;
    Ok(items)
}

async fn requests(
    today: &Today,
    caller: &Caller<'_>,
    subject: &Subject,
    employee_id: Uuid,
) -> Result<(Vec<OverviewRequest>, bool), AppError> {
    let now: DateTime<Utc> = today.now();
    let mut tx = today
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let refs: Vec<Uuid> = std::iter::once(employee_id)
        .chain(subject.membership_id)
        .collect();
    let mut found = approvals::requests::open_about(
        &mut tx,
        caller,
        subject,
        &refs,
        i64::from(MAX_WAITING) + 1,
    )
    .await?;
    let shown = usize::try_from(MAX_WAITING).unwrap_or(usize::MAX);
    let more = found.len() > shown;
    found.truncate(shown);
    let actors: Vec<Uuid> = found
        .iter()
        .filter_map(|request| request.waits_for_membership_id)
        .collect();
    let people = people::insights::refs_by_employee_or_membership(&mut tx, &actors).await?;
    tx.commit().await?;
    let items = found
        .into_iter()
        .map(|request| {
            let returned = request.status == approvals::requests::RequestStatus::Returned;
            OverviewRequest {
                id: request.id,
                request_type_code: request.request_type_code,
                type_name_ar: request.type_name_ar,
                type_name_en: request.type_name_en,
                returned,
                submitted_at: Timestamp::from_datetime(request.submitted_at),
                overdue: !returned && request.step_due_at.is_some_and(|due| due < now),
                waits_for: request
                    .waits_for_membership_id
                    .and_then(|id| people.get(&id).cloned()),
                waits_for_role_code: request.waits_for_role_code,
            }
        })
        .collect();
    Ok((items, more))
}

/// Today's leave is half a day only (T-0253 S2): one half, not both and no whole-day leave beside it.
fn only_half_a_day(absences: &[Absence], day: NaiveDate) -> bool {
    let mut today = absences
        .iter()
        .filter(|a| a.start_date.as_naive() <= day && day <= a.end_date.as_naive());
    let first = today.next().and_then(|absence| absence.day_part);
    first.is_some() && today.all(|other| other.day_part == first)
}

/// Leave is told before a public holiday inside it; without the right to attendance only leave and
/// the dates of service can tell. On a half-day leave (`half_day`) attendance tells: it knows which half he
/// works, and says "on leave" inside the other one (`attendance::now`).
fn status_of(
    facts: &OverviewFacts,
    day: NaiveDate,
    attendance: Option<&AttendanceNow>,
    leave: &OverviewLeave,
    half_day: bool,
) -> Option<PresenceStatus> {
    if day < facts.hire_date || facts.end_date.is_some_and(|end| day > end) {
        return Some(PresenceStatus::NotEmployed);
    }
    let attendance = attendance.map(|now| now.status);
    leave_or_attendance(leave.current.is_some(), half_day, attendance)
}

fn leave_or_attendance(
    on_leave: bool,
    half_day: bool,
    attendance: Option<PresenceStatus>,
) -> Option<PresenceStatus> {
    match (on_leave, attendance) {
        (true, Some(status)) if half_day => Some(status),
        (true, _) => Some(PresenceStatus::OnLeave),
        (false, status) => status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_refusal_closes_a_part() {
        assert_eq!(part("test", Ok(3)), (OverviewPartState::Open, Some(3)));
        let refused: Result<i32, AppError> = Err(access::AccessDenied.into());
        assert_eq!(part("test", refused), (OverviewPartState::Closed, None));
        let failed: Result<i32, AppError> = Err(AppError::internal());
        assert_eq!(part("test", failed), (OverviewPartState::Failed, None));
    }

    #[test]
    fn leave_is_split_into_the_present_and_the_next_one() {
        let absence = |from: (u32, u32), to: (u32, u32)| Absence {
            leave_request_id: Uuid::now_v7(),
            employee_id: Uuid::now_v7(),
            leave_type_code: "annual".into(),
            start_date: CivilDate::from_ymd(2026, from.0, from.1).unwrap(),
            end_date: CivilDate::from_ymd(2026, to.0, to.1).unwrap(),
            day_part: None,
        };
        let day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let now = absence((12, 8), (12, 10));
        let later = absence((12, 20), (12, 21));
        let leave = leave_of(
            OverviewPartState::Open,
            vec![now.clone(), later.clone()],
            day,
        );
        assert_eq!(
            leave.current.unwrap().leave_request_id,
            now.leave_request_id
        );
        assert_eq!(leave.next.unwrap().leave_request_id, later.leave_request_id);
    }

    #[test]
    fn on_a_half_day_leave_attendance_tells_where_he_is() {
        use leave::half_day::DayPart;
        let day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let on_day = |day_part: Option<DayPart>| Absence {
            leave_request_id: Uuid::now_v7(),
            employee_id: Uuid::now_v7(),
            leave_type_code: "annual".into(),
            start_date: CivilDate::from_naive(day),
            end_date: CivilDate::from_naive(day),
            day_part,
        };
        let (first, second) = (Some(DayPart::FirstHalf), Some(DayPart::SecondHalf));
        assert!(only_half_a_day(&[on_day(first)], day));
        assert!(!only_half_a_day(&[on_day(None)], day));
        assert!(!only_half_a_day(&[on_day(first), on_day(second)], day));
        assert!(!only_half_a_day(&[], day));
        assert!(!only_half_a_day(&[on_day(first)], day.succ_opt().unwrap()));

        use PresenceStatus::{AtWork, OnLeave};
        assert_eq!(leave_or_attendance(true, true, Some(AtWork)), Some(AtWork));
        // A whole day of leave, or no right to attendance: leave tells.
        assert_eq!(
            leave_or_attendance(true, false, Some(AtWork)),
            Some(OnLeave)
        );
        assert_eq!(leave_or_attendance(true, true, None), Some(OnLeave));
        // No leave today: attendance, or nothing.
        assert_eq!(
            leave_or_attendance(false, false, Some(AtWork)),
            Some(AtWork)
        );
        assert_eq!(leave_or_attendance(false, false, None), None);
    }
}
