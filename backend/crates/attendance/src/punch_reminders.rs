//! Punch reminders to the employee who checks in himself (card T-0265 slice 1). Four reminders around the shift,
//! each switched on by the company with its minutes (`time.punch_reminder.*`, 0 = off):
//!
//! | reminder | moment | sent when |
//! |---|---|---|
//! | [`PunchReminder::BeforeStart`] | shift start - minutes | he has no punch of that day yet |
//! | [`PunchReminder::BeforeLate`] | end of the late grace - minutes | he has no punch of that day yet |
//! | [`PunchReminder::BeforeEnd`] | shift end - minutes | he is in (his last punch is a check-in) |
//! | [`PunchReminder::AfterEnd`] | shift end + minutes | he is still in (no check-out) |
//!
//! On a day with a flexible start (T-0255) "before start" stays at the earliest start, the late grace ends after
//! the **latest** allowed start, and the two end reminders follow the end **he** owes: the shift end moved by
//! [`DayPlan::end_moved_by`], the same minutes the judged day uses (his check-in as the day reads it, never the
//! minutes of an approved absence). Nothing is sent at the plain end to a person whose end moved.
//!
//! On a day with a half-day leave (T-0253 S2, [`crate::half_leave`]) the reminders follow the half he works: after
//! a first half on leave "before start" and "before late" count from the end of the leave, before a second half on
//! leave the two end reminders count from its start. Nothing is sent for the half he is on leave, and the leave
//! does not silence the other half. A half whose times no longer fit the schedule is a leave day: no reminder.
//!
//! Who gets them: an active employee with a user, in a company whose self check-in is on, whose location policy
//! is not BLOCKED, who is not exempt from punching, on a work day of his **published** schedule with fixed hours
//! (an OPEN pattern has no start or end to remind of), not on a public holiday and not on approved leave. The
//! shift's times are read in the time zone of his work location ([`crate::zones`]), so a site in another zone is
//! reminded at its own local time.
//!
//! The per-minute job [`REMIND_JOB`] of each company (registered when a reminder is switched on, switched off with
//! the last one) sends what fell due in the last [`LOOKBACK_MINUTES`]: a short worker pause loses nothing, and a
//! long one does not send stale reminders. Each reminder is one in-app notification
//! ([`alerts::NotificationKind::PunchReminder`], `state` = the reminder, `due_date` = the work day) with the
//! dedupe key of that employee, day and reminder: a job retry or an overlapping look-back adds nothing.
//!
//! Slice 1b: the employee may mute "before start" and "before end" for himself ([`PunchReminderMutes`],
//! `time_punch_reminder_mutes`, migration 0119; `/v1/me/punch-reminders`). The other two follow the company only.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, CivilDate, Clock, TenantContext};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tenancy::settings::{PUNCH_REMINDER_KEYS, PunchReminderMinutes, SELF_PUNCH_ENABLED};
use uuid::Uuid;

use crate::book::{load_book, unit_chains};
use crate::compute::{Away, DayFacts, DayPlan, Punch, PunchDirection, compute_day, union};
use crate::half_leave::{LeaveDayPart, day_leave, hours_of};
use crate::outside::AcceptedPunches;
use crate::policies::{TimePolicyKind, load_kind};
use crate::punch_location::PunchLocationMode;
use crate::punch_location::overrides::{override_map, pick};
use crate::punches::punches_between;
use crate::zones::LocationZones;
use crate::{AbsenceCalendar, Attendance, PUNCH_SELF, query_failed, require_on_employee};

pub const REMIND_JOB: JobKind = JobKind::from_static("time.punch_reminders.send");
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("time.punch_reminders");
/// Every minute.
pub const CRON: &str = "* * * * *";
/// A reminder whose moment passed at most this long ago is still sent.
pub const LOOKBACK_MINUTES: i64 = 10;

/// One of the four reminders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PunchReminder {
    BeforeStart,
    BeforeLate,
    BeforeEnd,
    AfterEnd,
}

impl PunchReminder {
    pub const ALL: [PunchReminder; 4] = [
        PunchReminder::BeforeStart,
        PunchReminder::BeforeLate,
        PunchReminder::BeforeEnd,
        PunchReminder::AfterEnd,
    ];

    /// The `state` of the notification.
    pub const fn code(self) -> &'static str {
        match self {
            PunchReminder::BeforeStart => "BEFORE_START",
            PunchReminder::BeforeLate => "BEFORE_LATE",
            PunchReminder::BeforeEnd => "BEFORE_END",
            PunchReminder::AfterEnd => "AFTER_END",
        }
    }

    /// Whether the reminder still says something to a person with these punches of the day (oldest first).
    pub fn wanted(self, punches: &[Punch]) -> bool {
        let still_in = punches
            .last()
            .is_some_and(|last| last.direction == PunchDirection::In);
        match self {
            PunchReminder::BeforeStart | PunchReminder::BeforeLate => punches.is_empty(),
            PunchReminder::BeforeEnd | PunchReminder::AfterEnd => still_in,
        }
    }
}

/// The moments of the reminders that are on, for a work day with fixed hours; none for a rest day or an OPEN
/// pattern. With more than one period the day's first start and last end count. A "before late" that would not
/// come after an enabled "before start" is left out (one reminder for one moment).
///
/// On a flexible day the late grace is counted from the latest allowed start, and the two end reminders are
/// given for the earliest end (a check-in at the start): [`end_moment`] moves them for one person.
pub fn moments(
    plan: &DayPlan,
    date: NaiveDate,
    minutes: &PunchReminderMinutes,
) -> Vec<(PunchReminder, DateTime<Utc>)> {
    moments_beside(plan, date, minutes, None)
}

/// [`moments`] of a day with a half-day leave whose hours are `leave_half` (T-0253 S2): he is expected when a
/// leave at the start of the day ends, and until a leave at the end of the day begins. The late grace is counted
/// from the later of the latest flexible start and the end of the leave, as the judged day counts it.
pub fn moments_beside(
    plan: &DayPlan,
    date: NaiveDate,
    minutes: &PunchReminderMinutes,
    leave_half: Option<Away>,
) -> Vec<(PunchReminder, DateTime<Utc>)> {
    if !plan.work_day {
        return Vec::new();
    }
    let Some((scheduled_start, scheduled_end)) = plan.bounds(date) else {
        return Vec::new();
    };
    let start = match leave_half {
        Some(leave) if leave.from <= scheduled_start => leave.to,
        _ => scheduled_start,
    };
    let end = match leave_half {
        Some(leave) if leave.to >= scheduled_end => leave.from,
        _ => scheduled_end,
    };
    let before_start = minutes
        .before_start
        .map(|before| start - Duration::minutes(before));
    let latest_start = (scheduled_start + Duration::minutes(plan.flexible_minutes())).max(start);
    let before_late = minutes
        .before_late
        .map(|before| {
            latest_start + Duration::minutes(plan.tolerance.late_grace_minutes)
                - Duration::minutes(before)
        })
        .filter(|late| before_start.is_none_or(|first| *late > first));
    [
        (PunchReminder::BeforeStart, before_start),
        (PunchReminder::BeforeLate, before_late),
        (
            PunchReminder::BeforeEnd,
            minutes
                .before_end
                .map(|before| end - Duration::minutes(before)),
        ),
        (
            PunchReminder::AfterEnd,
            minutes
                .after_end
                .map(|after| end + Duration::minutes(after)),
        ),
    ]
    .into_iter()
    .filter_map(|(reminder, at)| Some((reminder, at?)))
    .collect()
}

/// Whether the reminder follows the end of the day (and so moves with it on a flexible day).
const fn at_the_end(reminder: PunchReminder) -> bool {
    matches!(reminder, PunchReminder::BeforeEnd | PunchReminder::AfterEnd)
}

/// The moment of an end reminder for one person: `earliest` (from [`moments`]) later by the minutes the end of
/// his day moved. `punches` are those of the day as the judged day reads them, `accepted` the instants HR
/// accepted among them, `away` his approved short absences of the day, `leave_half` the hours of his half-day
/// leave. The check-in is the one the judged day finds, and the minutes are [`DayPlan::end_moved_by`]: never a
/// second formula.
pub fn end_moment(
    plan: &DayPlan,
    date: NaiveDate,
    earliest: DateTime<Utc>,
    punches: &[Punch],
    accepted: &[DateTime<Utc>],
    away: &[Away],
    leave_half: &[Away],
) -> DateTime<Utc> {
    if plan.flexible_minutes() == 0 {
        return earliest;
    }
    let with_leave;
    let not_expected = if leave_half.is_empty() {
        away
    } else {
        with_leave = union(away, leave_half);
        &with_leave
    };
    let day = compute_day(&DayFacts {
        date,
        employed: true,
        holiday: false,
        leave: false,
        exempt: false,
        plan: Some(plan),
        punches,
        correction: None,
        away,
        whole_day_away: false,
        leave_half,
        accepted,
    });
    earliest + Duration::minutes(plan.end_moved_by(date, day.check_in, not_expected))
}

/// A reminder that fell due, before the day's facts (holiday, leave, punches) are read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Due {
    employee: Uuid,
    member: Uuid,
    date: NaiveDate,
    reminder: PunchReminder,
    /// The punches of this day lie in this window.
    window: (DateTime<Utc>, DateTime<Utc>),
    /// An end reminder of a flexible day: its earliest moment. Whether it is due for this person is known only
    /// with his check-in ([`end_moment`]).
    moving: Option<DateTime<Utc>>,
    /// The day's plan: what his leave of the day is read against.
    plan: DayPlan,
    /// None: the moment of a day without leave. A half: the moment of a day with THAT half on leave. Which of
    /// them is his is known only with his leave.
    beside: Option<LeaveDayPart>,
}

impl Due {
    /// Is this the moment of the reminder for a person whose half-day leave of the day is `half`? A half on leave
    /// moves the reminders at its own end of the day; the others stay those of a day without leave.
    fn is_for(&self, half: Option<LeaveDayPart>) -> bool {
        let moved = match half {
            Some(LeaveDayPart::FirstHalf) => !at_the_end(self.reminder),
            Some(LeaveDayPart::SecondHalf) => at_the_end(self.reminder),
            None => false,
        };
        self.beside == half.filter(|_| moved)
    }
}

/// Sends the reminders of the transaction's company that fell due in the [`LOOKBACK_MINUTES`] before `now`
/// (inclusive of `now`). Returns how many notifications were written. Idempotent.
pub async fn send_due(
    tx: &mut TenantTx,
    calendar: &dyn AbsenceCalendar,
    now: DateTime<Utc>,
) -> Result<u64, AppError> {
    let minutes = tenancy::settings::punch_reminder_minutes(tx).await?;
    if !minutes.any() || !tenancy::settings::self_punch_settings(tx).await?.enabled {
        return Ok(0);
    }
    let employees: Vec<EmployeeFacts> = people::directory::active_employees(tx)
        .await?
        .into_iter()
        .filter(|employee| employee.membership_id.is_some())
        .collect();
    if employees.is_empty() {
        return Ok(0);
    }
    let book = load_book(tx).await?;
    let zones = LocationZones::read(tx, &employees).await?;
    let chains = unit_chains(tx, &employees).await?;
    let since = now - Duration::minutes(LOOKBACK_MINUTES);

    let mut due: Vec<Due> = Vec::new();
    for employee in &employees {
        let Some(member) = employee.membership_id else {
            continue;
        };
        let chain = chains.get(&employee.id).map_or(&[][..], Vec::as_slice);
        let today = zones.local_date(employee.id, now);
        // Yesterday too: a night shift ends, and its "after end" comes, on the next calendar day. Tomorrow too: a
        // shift that starts shortly after midnight has its "before start" on the evening before (q883-1).
        for date in [today - Duration::days(1), today, today + Duration::days(1)] {
            let employed =
                employee.hire_date <= date && employee.end_date.is_none_or(|end| date <= end);
            if !employed || book.exempt(employee.id, date) {
                continue;
            }
            let resolved = book.resolve(employee.id, chain, date, false);
            let plan = book.plan(&resolved, date, book.ramadan(employee.id, date));
            let (Some(plan), window) = zones.day(employee.id, plan, date) else {
                continue;
            };
            // The end of a flexible day moves by at most its flexible minutes: an end reminder may be due
            // anywhere from its earliest moment to that much later.
            let flexible = plan.flexible_minutes();
            // The moments of the day as it is, and of the day with either half on leave (only the reminders
            // that half moves): whether he has such a leave is read below, for those who are due at all.
            let plain = moments(&plan, date, &minutes)
                .into_iter()
                .map(|moment| (None, moment));
            let halves = [LeaveDayPart::FirstHalf, LeaveDayPart::SecondHalf];
            let beside = halves.into_iter().flat_map(|part| {
                let hours = hours_of(&plan, date, part);
                let moved = hours.map_or_else(Vec::new, |hours| {
                    moments_beside(&plan, date, &minutes, Some(hours))
                });
                let at_its_end = move |(reminder, _): &(PunchReminder, DateTime<Utc>)| {
                    at_the_end(*reminder) == (part == LeaveDayPart::SecondHalf)
                };
                moved
                    .into_iter()
                    .filter(at_its_end)
                    .map(move |moment| (Some(part), moment))
            });
            for (beside, (reminder, at)) in plain.chain(beside).collect::<Vec<_>>() {
                let moving = flexible > 0 && at_the_end(reminder);
                let latest = if moving {
                    at + Duration::minutes(flexible)
                } else {
                    at
                };
                if since < latest && at <= now {
                    due.push(Due {
                        employee: employee.id,
                        member,
                        date,
                        reminder,
                        window,
                        moving: moving.then_some(at),
                        plan: plan.clone(),
                        beside,
                    });
                }
            }
        }
    }
    if due.is_empty() {
        return Ok(0);
    }

    // Only now the reads that cost per person: nearly every minute has nobody due.
    let ids: Vec<Uuid> = due
        .iter()
        .map(|one| one.employee)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let allowed = self_punchers(tx, &employees, &ids, &chains, privacy::saudi_date(now)).await?;
    let (Some(from), Some(to)) = (
        due.iter().map(|one| one.date).min(),
        due.iter().map(|one| one.date).max(),
    ) else {
        return Ok(0);
    };
    let holidays = calendar.holidays_of(tx, &ids, from, to).await?;
    let leaves = calendar.approved_leave(tx, &ids, from, to).await?;
    // T-0237: whoever may be away the whole day is not reminded to punch.
    let allowed_away = crate::short_absence::whole_days(tx, &ids, from, to).await?;
    let (Some(first), Some(last)) = (
        due.iter().map(|one| one.window.0).min(),
        due.iter().map(|one| one.window.1).max(),
    ) else {
        return Ok(0);
    };
    let punches: BTreeMap<Uuid, Vec<Punch>> = punches_between(tx, &ids, first, last).await?;
    // Only when an end reminder of a flexible day is near: what the judged day needs to find his check-in.
    let moving: Vec<Uuid> = due
        .iter()
        .filter(|one| one.moving.is_some())
        .map(|one| one.employee)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let (accepted, mut absences) = if moving.is_empty() {
        (None, HashMap::new())
    } else {
        (
            Some(AcceptedPunches::read(tx, &moving, first, last).await?),
            crate::short_absence::approved(tx, &moving, from, to).await?,
        )
    };

    let muted = mutes_of(tx, &ids).await?;

    let mut sent = 0;
    for one in due {
        if muted
            .get(&one.employee)
            .is_some_and(|mutes| mutes.silences(one.reminder))
        {
            continue;
        }
        if !allowed.contains(&one.employee)
            || holidays.on(one.employee, one.date)
            || allowed_away.approved(one.employee, one.date)
        {
            continue;
        }
        // A leave day gets no reminder. On a half-day leave only the moments of the half he works count.
        let leave = day_leave(&leaves, one.employee, one.date, Some(&one.plan));
        let half = leave
            .half
            .filter(|half| half.judged)
            .map(|half| half.half.part);
        if leave.whole || !one.is_for(half) {
            continue;
        }
        let own = punches.get(&one.employee).map_or(&[][..], Vec::as_slice);
        let of_day: Vec<Punch> = own
            .iter()
            .filter(|punch| one.window.0 <= punch.at && punch.at < one.window.1)
            .copied()
            .collect();
        if !one.reminder.wanted(&of_day) {
            continue;
        }
        if let (Some(earliest), Some(accepted)) = (one.moving, &accepted) {
            let read = accepted.day(one.employee, one.date, one.window, own);
            let away = absences
                .remove(&(one.employee, one.date))
                .unwrap_or_default();
            let at = end_moment(
                &one.plan,
                one.date,
                earliest,
                &read.punches,
                &read.accepted,
                &away,
                leave.hours(),
            );
            absences.insert((one.employee, one.date), away);
            if !(since < at && at <= now) {
                continue;
            }
        }
        let notice = alerts::Notice::new(
            alerts::NotificationKind::PunchReminder,
            alerts::EntityType::Employee,
            one.employee,
        )
        .with(alerts::NotificationParams {
            due_date: Some(CivilDate::from_naive(one.date)),
            state: Some(one.reminder.code().to_owned()),
            ..alerts::NotificationParams::default()
        })
        .once_per(format!("{}.{}", one.date, one.reminder.code()));
        sent += alerts::notify(tx, &notice, &[one.member]).await?;
    }
    Ok(sent)
}

/// Those of `ids` whose location policy lets them check in themselves (any mode but BLOCKED).
async fn self_punchers(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    ids: &[Uuid],
    chains: &HashMap<Uuid, Vec<Uuid>>,
    today: NaiveDate,
) -> Result<BTreeSet<Uuid>, AppError> {
    let policies = load_kind(tx, TimePolicyKind::PunchLocation, today).await?;
    let own = override_map(tx).await?;
    let mut allowed = BTreeSet::new();
    for employee in employees.iter().filter(|one| ids.contains(&one.id)) {
        let chain = chains.get(&employee.id).map_or(&[][..], Vec::as_slice);
        let own = own.get(&employee.id).map(|policy| (*policy, 0));
        if pick(&policies, own, employee.id, chain)?.rules.mode != PunchLocationMode::Blocked {
            allowed.insert(employee.id);
        }
    }
    Ok(allowed)
}

// --- the employee's own mute (slice 1b) ---------------------------------------------------------------

/// Audit action of an employee changing which reminders he muted for himself.
pub const MUTES_CHANGED: Action = Action::new("time.punch_reminder.mute");
const MUTES_ENTITY_TYPE: &str = "time_punch_reminder_mutes";

/// The two reminders an employee may mute for himself. "The late grace ends soon" and "you have not checked out"
/// follow the company's settings only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PunchReminderMutes {
    /// True: no "your shift starts soon" reminder.
    pub before_start: bool,
    /// True: no "your shift ends soon" reminder.
    pub before_end: bool,
}

impl PunchReminderMutes {
    /// Whether this choice keeps `reminder` from being sent.
    pub fn silences(&self, reminder: PunchReminder) -> bool {
        match reminder {
            PunchReminder::BeforeStart => self.before_start,
            PunchReminder::BeforeEnd => self.before_end,
            PunchReminder::BeforeLate | PunchReminder::AfterEnd => false,
        }
    }
}

/// `GET /v1/me/punch-reminders`: the company's reminders and what the caller muted for himself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyPunchReminders {
    /// Minutes before the shift starts; null = the company switched this reminder off.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before_start_minutes: Option<i32>,
    /// Minutes before the late grace ends; null = off. Cannot be muted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before_late_minutes: Option<i32>,
    /// Minutes before the shift ends; null = off.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before_end_minutes: Option<i32>,
    /// Minutes after the shift ended without a check-out; null = off. Cannot be muted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub after_end_minutes: Option<i32>,
    pub muted: PunchReminderMutes,
}

/// The stored choices of `employees`; one without a row is left out (nothing muted).
async fn mutes_of(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, PunchReminderMutes>, AppError> {
    let rows: Vec<(Uuid, bool, bool)> = sqlx::query_as(
        "SELECT employee_id, before_start, before_end FROM time_punch_reminder_mutes \
         WHERE tenant_id = $1 AND employee_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read punch reminder mutes"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, before_start, before_end)| {
            (
                employee,
                PunchReminderMutes {
                    before_start,
                    before_end,
                },
            )
        })
        .collect())
}

/// The caller's own employee with `time.punch.self` on him: 403 without the right, 404 when not linked.
async fn own_employee(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<EmployeeFacts, AppError> {
    caller.grants(tx, PUNCH_SELF).await?;
    let employee = people::directory::employee_of_membership(tx, caller.principal.membership_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(tx, caller, PUNCH_SELF, employee).await
}

async fn mine_in(tx: &mut TenantTx, employee: Uuid) -> Result<MyPunchReminders, AppError> {
    let minutes = tenancy::settings::punch_reminder_minutes(tx).await?;
    let muted = mutes_of(tx, &[employee])
        .await?
        .remove(&employee)
        .unwrap_or_default();
    let shown = |minutes: Option<i64>| minutes.and_then(|minutes| i32::try_from(minutes).ok());
    Ok(MyPunchReminders {
        before_start_minutes: shown(minutes.before_start),
        before_late_minutes: shown(minutes.before_late),
        before_end_minutes: shown(minutes.before_end),
        after_end_minutes: shown(minutes.after_end),
        muted,
    })
}

/// Needs `time.punch.self` on the caller's own employee (a member with no employee: 404).
pub async fn mine(module: &Attendance, caller: &Caller<'_>) -> Result<MyPunchReminders, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller).await?;
    let view = mine_in(&mut tx, employee.id).await?;
    tx.commit().await?;
    Ok(view)
}

/// Needs `time.punch.self` on the caller's own employee (a member with no employee: 404). Stores which of the two
/// reminders he muted, on his own employee only; the same choice again changes nothing. Audited.
pub async fn set_mine(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &PunchReminderMutes,
) -> Result<MyPunchReminders, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller).await?;
    // One writer per employee at a time, so the audit's "before" is the row this write replaces.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('time_punch_reminder_mutes/' || $1::uuid::text, 0))")
        .bind(employee.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock punch reminder mutes"))?;
    let before = mutes_of(&mut tx, &[employee.id])
        .await?
        .remove(&employee.id)
        .unwrap_or_default();
    if before != *input {
        sqlx::query(
            "INSERT INTO time_punch_reminder_mutes (tenant_id, employee_id, before_start, before_end) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (tenant_id, employee_id) DO UPDATE SET before_start = EXCLUDED.before_start, \
               before_end = EXCLUDED.before_end",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee.id)
        .bind(input.before_start)
        .bind(input.before_end)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("store punch reminder mutes"))?;
        let event = AuditEvent {
            action: MUTES_CHANGED,
            entity_type: MUTES_ENTITY_TYPE,
            entity_id: Some(employee.id),
            before: Some(json!(before)),
            after: Some(json!(input)),
        };
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            event,
        )
        .await?;
    }
    let view = mine_in(&mut tx, employee.id).await?;
    tx.commit().await?;
    Ok(view)
}

// --- the schedule -----------------------------------------------------------------------------------

/// Registers the company's per-minute schedule when a reminder is on, and switches it off with the last one (in
/// the caller's transaction).
pub async fn sync_schedule(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<(), AppError> {
    let wanted = tenancy::settings::punch_reminder_minutes(tx).await?.any();
    let exists = jobs::schedule_exists(tx, &SCHEDULE).await?;
    if wanted {
        let spec = ScheduleSpec {
            name: SCHEDULE,
            kind: REMIND_JOB,
            payload: json!({}),
            cron: CronSchedule::saudi(CRON)?,
            retry: Retry::UpTo(2),
        };
        jobs::upsert_schedule(tx, &spec, now).await?;
    } else if exists {
        jobs::disable_schedule(tx, &SCHEDULE).await?;
    }
    Ok(())
}

/// After the company changed its settings: brings the schedule in step when a reminder key or the self check-in
/// switch was among them. Any error is logged, never returned: the settings are saved already, and the next save
/// tries again.
pub async fn settings_changed<'k>(
    module: &Attendance,
    tenant: &TenantContext,
    keys: impl IntoIterator<Item = &'k str>,
) {
    if !keys
        .into_iter()
        .any(|key| PUNCH_REMINDER_KEYS.contains(&key) || key == SELF_PUNCH_ENABLED)
    {
        return;
    }
    let synced = async {
        let mut tx = module.database.begin_tenant(tenant).await?;
        sync_schedule(&mut tx, module.now()).await?;
        tx.commit().await?;
        Ok::<(), AppError>(())
    }
    .await;
    if let Err(error) = synced {
        tracing::warn!(code = ?error.code, "the punch reminder schedule was not brought in step after a settings change");
    }
}

/// The [`REMIND_JOB`] handler: one transaction of the job's tenant.
#[derive(Clone)]
pub struct RemindHandler {
    pub calendar: Arc<dyn AbsenceCalendar>,
    pub clock: Arc<dyn Clock>,
}

impl JobHandler for RemindHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let mut tx = job.begin().await?;
            let sent = send_due(&mut tx, self.calendar.as_ref(), self.clock.now())
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "punch reminders failed");
                    JobFailure::retry("punch reminders failed")
                })?;
            tx.commit().await?;
            if sent > 0 {
                tracing::info!(sent, "punch reminders sent");
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveTime;

    use super::*;
    use crate::compute::{ShiftRule, local_instant};

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 13).unwrap()
    }

    fn at(hour: u32, minute: u32) -> DateTime<Utc> {
        local_instant(day(), NaiveTime::from_hms_opt(hour, minute, 0).unwrap())
    }

    /// 08:00 to 17:00 with 15 minutes of grace, every day.
    fn plan() -> DayPlan {
        ShiftRule::single(
            NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
            NaiveTime::from_hms_opt(17, 0, 0).unwrap(),
            15,
            vec![1, 2, 3, 4, 5, 6, 7],
        )
        .plan(day(), false)
    }

    fn all(
        before_start: i64,
        before_late: i64,
        before_end: i64,
        after_end: i64,
    ) -> PunchReminderMinutes {
        PunchReminderMinutes {
            before_start: Some(before_start),
            before_late: Some(before_late),
            before_end: Some(before_end),
            after_end: Some(after_end),
        }
    }

    #[test]
    fn each_reminder_has_its_minute() {
        assert_eq!(
            moments(&plan(), day(), &all(10, 5, 5, 5)),
            vec![
                (PunchReminder::BeforeStart, at(7, 50)),
                (PunchReminder::BeforeLate, at(8, 10)),
                (PunchReminder::BeforeEnd, at(16, 55)),
                (PunchReminder::AfterEnd, at(17, 5)),
            ]
        );
    }

    #[test]
    fn a_reminder_that_is_off_has_no_moment() {
        let only_late = PunchReminderMinutes {
            before_late: Some(5),
            ..PunchReminderMinutes::default()
        };
        assert_eq!(
            moments(&plan(), day(), &only_late),
            vec![(PunchReminder::BeforeLate, at(8, 10))]
        );
        assert!(moments(&plan(), day(), &PunchReminderMinutes::default()).is_empty());
    }

    #[test]
    fn before_late_is_left_out_when_it_would_not_come_after_before_start() {
        // Grace 15, 30 minutes before its end = 07:45, earlier than "10 minutes before the start" (07:50).
        let kinds: Vec<PunchReminder> = moments(&plan(), day(), &all(10, 30, 5, 5))
            .into_iter()
            .map(|(reminder, _)| reminder)
            .collect();
        assert!(!kinds.contains(&PunchReminder::BeforeLate));
        assert!(kinds.contains(&PunchReminder::BeforeStart));
    }

    #[test]
    fn a_rest_day_has_no_reminder() {
        assert!(moments(&DayPlan::rest(), day(), &all(10, 5, 5, 5)).is_empty());
    }

    #[test]
    fn the_times_follow_the_plans_offset() {
        // The same shift read two hours west of Saudi time starts two hours later in UTC.
        let west = plan().at_offset(chrono::FixedOffset::east_opt(3600).unwrap());
        let first = moments(&west, day(), &all(10, 5, 5, 5))[0];
        assert_eq!(first, (PunchReminder::BeforeStart, at(9, 50)));
    }

    #[test]
    fn the_punches_decide_whether_a_reminder_still_says_something() {
        use PunchDirection::{In, Out};
        let punch = |hour, direction| Punch {
            at: at(hour, 0),
            direction,
        };
        let none: [Punch; 0] = [];
        let came = [punch(8, In)];
        let left = [punch(8, In), punch(17, Out)];
        for reminder in [PunchReminder::BeforeStart, PunchReminder::BeforeLate] {
            assert!(reminder.wanted(&none));
            assert!(!reminder.wanted(&came));
        }
        for reminder in [PunchReminder::BeforeEnd, PunchReminder::AfterEnd] {
            assert!(!reminder.wanted(&none), "absent: nothing to check out of");
            assert!(reminder.wanted(&came));
            assert!(!reminder.wanted(&left));
        }
    }

    // --- T-0255: a flexible start -------------------------------------------------------------------------

    /// `start` to `end` with 15 minutes of grace; the start may move two hours later.
    fn flexible(start: u32, end: u32) -> DayPlan {
        let mut rule = ShiftRule::single(
            NaiveTime::from_hms_opt(start, 0, 0).unwrap(),
            NaiveTime::from_hms_opt(end, 0, 0).unwrap(),
            15,
            vec![1, 2, 3, 4, 5, 6, 7],
        );
        rule.tolerance.flexible_start_minutes = 120;
        rule.plan(day(), false)
    }

    fn came(hour: u32, minute: u32) -> [Punch; 1] {
        [Punch {
            at: at(hour, minute),
            direction: PunchDirection::In,
        }]
    }

    #[test]
    fn a_flexible_day_counts_the_grace_from_the_latest_start() {
        // 07:00-15:00, the start may move to 09:00: "before start" stays at the earliest start, the grace ends
        // at 09:15, and the end reminders are given for the earliest end.
        assert_eq!(
            moments(&flexible(7, 15), day(), &all(10, 5, 5, 5)),
            vec![
                (PunchReminder::BeforeStart, at(6, 50)),
                (PunchReminder::BeforeLate, at(9, 10)),
                (PunchReminder::BeforeEnd, at(14, 55)),
                (PunchReminder::AfterEnd, at(15, 5)),
            ]
        );
    }

    #[test]
    fn the_end_reminders_follow_the_end_he_owes() {
        let plan = flexible(7, 15);
        let end = |punches: &[Punch], away: &[Away]| {
            (
                end_moment(&plan, day(), at(14, 55), punches, &[], away, &[]),
                end_moment(&plan, day(), at(15, 5), punches, &[], away, &[]),
            )
        };
        // In at the earliest start: the plain end.
        assert_eq!(end(&came(7, 0), &[]), (at(14, 55), at(15, 5)));
        // In at 08:30: the end is 16:30.
        assert_eq!(end(&came(8, 30), &[]), (at(16, 25), at(16, 35)));
        // In after the latest start: the end moves by the two flexible hours only.
        assert_eq!(end(&came(9, 40), &[]), (at(16, 55), at(17, 5)));
        // 07:00-08:30 approved away, in at 08:30: he owes none of those minutes at the end.
        let away = [Away {
            from: at(7, 0),
            to: at(8, 30),
        }];
        assert_eq!(end(&came(8, 30), &away), (at(14, 55), at(15, 5)));
        // The minutes are the judged day's own.
        assert_eq!(plan.end_moved_by(day(), Some(at(8, 30)), &[]), 90);
        assert_eq!(plan.end_moved_by(day(), Some(at(8, 30)), &away), 0);
    }

    #[test]
    fn a_day_without_a_flexible_start_keeps_its_end() {
        assert_eq!(plan().end_moved_by(day(), Some(at(8, 40)), &[]), 0);
        assert_eq!(
            end_moment(&plan(), day(), at(16, 55), &came(8, 40), &[], &[], &[]),
            at(16, 55)
        );
    }

    #[test]
    fn a_flexible_night_shift_ends_later_on_the_next_day() {
        // 22:00-06:00, in at 23:00: the end is 07:00 of the next calendar day.
        let plan = flexible(22, 6);
        let next = |hour, minute| at(hour, minute) + Duration::days(1);
        let found = moments(&plan, day(), &all(10, 5, 5, 5));
        assert_eq!(found[2], (PunchReminder::BeforeEnd, next(5, 55)));
        assert_eq!(found[3], (PunchReminder::AfterEnd, next(6, 5)));
        assert_eq!(
            end_moment(&plan, day(), next(6, 5), &came(23, 0), &[], &[], &[]),
            next(7, 5)
        );
    }

    /// The hours of one half of the 08:00-17:00 day: 08:00-12:30 and 12:30-17:00.
    fn half(part: LeaveDayPart) -> Away {
        hours_of(&plan(), day(), part).unwrap()
    }

    #[test]
    fn a_first_half_on_leave_moves_the_start_reminders_to_the_end_of_the_leave() {
        // He is expected at 12:30: 10 minutes before = 12:20; the grace ends at 12:45, 5 before = 12:40.
        // The end of the day is his own: 16:55 and 17:05.
        assert_eq!(
            moments_beside(
                &plan(),
                day(),
                &all(10, 5, 5, 5),
                Some(half(LeaveDayPart::FirstHalf))
            ),
            vec![
                (PunchReminder::BeforeStart, at(12, 20)),
                (PunchReminder::BeforeLate, at(12, 40)),
                (PunchReminder::BeforeEnd, at(16, 55)),
                (PunchReminder::AfterEnd, at(17, 5)),
            ]
        );
    }

    #[test]
    fn a_second_half_on_leave_moves_the_end_reminders_to_the_start_of_the_leave() {
        // He works until 12:30: 12:25 and 12:35. The morning is his own.
        assert_eq!(
            moments_beside(
                &plan(),
                day(),
                &all(10, 5, 5, 5),
                Some(half(LeaveDayPart::SecondHalf))
            ),
            vec![
                (PunchReminder::BeforeStart, at(7, 50)),
                (PunchReminder::BeforeLate, at(8, 10)),
                (PunchReminder::BeforeEnd, at(12, 25)),
                (PunchReminder::AfterEnd, at(12, 35)),
            ]
        );
    }

    #[test]
    fn a_flexible_start_does_not_begin_again_after_a_first_half_on_leave() {
        // 07:00-15:00, start may move to 09:00; the first half 07:00-11:00 is leave. He is expected at 11:00,
        // later than the latest flexible start, so the grace is counted from 11:00: 11:15 - 5 = 11:10.
        let plan = flexible(7, 15);
        let leave = hours_of(&plan, day(), LeaveDayPart::FirstHalf).unwrap();
        let found = moments_beside(&plan, day(), &all(10, 5, 5, 5), Some(leave));
        assert_eq!(found[0], (PunchReminder::BeforeStart, at(10, 50)));
        assert_eq!(found[1], (PunchReminder::BeforeLate, at(11, 10)));
        // In at 11:00 beside that leave: nothing is owed at the end.
        assert_eq!(
            end_moment(&plan, day(), at(15, 5), &came(11, 0), &[], &[], &[leave]),
            at(15, 5)
        );
    }

    #[test]
    fn a_second_half_on_leave_ends_a_flexible_day_later_by_the_late_start() {
        // 07:00-15:00 flexible, the second half 11:00-15:00 is leave: the earliest end is 11:00. In at 08:30 he
        // owes 90 minutes, so "after end" (11:05) comes at 12:35.
        let plan = flexible(7, 15);
        let leave = hours_of(&plan, day(), LeaveDayPart::SecondHalf).unwrap();
        let found = moments_beside(&plan, day(), &all(10, 5, 5, 5), Some(leave));
        assert_eq!(found[3], (PunchReminder::AfterEnd, at(11, 5)));
        assert_eq!(
            end_moment(&plan, day(), at(11, 5), &came(8, 30), &[], &[], &[leave]),
            at(12, 35)
        );
    }

    #[test]
    fn each_moment_belongs_to_the_day_without_leave_or_to_the_half_that_moves_it() {
        use LeaveDayPart::{FirstHalf, SecondHalf};
        let due = |reminder, beside| Due {
            employee: Uuid::nil(),
            member: Uuid::nil(),
            date: day(),
            reminder,
            window: (at(0, 0), at(23, 59)),
            moving: None,
            plan: plan(),
            beside,
        };
        // No leave: only the plain moments.
        assert!(due(PunchReminder::BeforeStart, None).is_for(None));
        assert!(!due(PunchReminder::BeforeStart, Some(FirstHalf)).is_for(None));
        assert!(!due(PunchReminder::AfterEnd, Some(SecondHalf)).is_for(None));
        // First half on leave: the start reminders are the moved ones, the end reminders the plain ones. The
        // plain 07:50 must not reach him in his leave.
        assert!(!due(PunchReminder::BeforeStart, None).is_for(Some(FirstHalf)));
        assert!(!due(PunchReminder::BeforeLate, None).is_for(Some(FirstHalf)));
        assert!(due(PunchReminder::BeforeStart, Some(FirstHalf)).is_for(Some(FirstHalf)));
        assert!(due(PunchReminder::BeforeLate, Some(FirstHalf)).is_for(Some(FirstHalf)));
        assert!(due(PunchReminder::BeforeEnd, None).is_for(Some(FirstHalf)));
        assert!(!due(PunchReminder::BeforeStart, Some(SecondHalf)).is_for(Some(FirstHalf)));
        // Second half on leave: the other way round. The plain 17:05 must not reach him in his leave.
        assert!(due(PunchReminder::BeforeStart, None).is_for(Some(SecondHalf)));
        assert!(!due(PunchReminder::BeforeEnd, None).is_for(Some(SecondHalf)));
        assert!(!due(PunchReminder::AfterEnd, None).is_for(Some(SecondHalf)));
        assert!(due(PunchReminder::AfterEnd, Some(SecondHalf)).is_for(Some(SecondHalf)));
        assert!(!due(PunchReminder::AfterEnd, Some(FirstHalf)).is_for(Some(SecondHalf)));
    }

    #[test]
    fn only_before_start_and_before_end_can_be_muted() {
        let all = PunchReminderMutes {
            before_start: true,
            before_end: true,
        };
        assert!(all.silences(PunchReminder::BeforeStart));
        assert!(all.silences(PunchReminder::BeforeEnd));
        assert!(!all.silences(PunchReminder::BeforeLate));
        assert!(!all.silences(PunchReminder::AfterEnd));
        let none = PunchReminderMutes::default();
        assert!(PunchReminder::ALL.iter().all(|one| !none.silences(*one)));
    }

    #[test]
    fn the_codes_fit_a_notification_state() {
        for reminder in PunchReminder::ALL {
            assert!(alerts::kinds::is_enum_code(reminder.code()));
        }
    }
}
