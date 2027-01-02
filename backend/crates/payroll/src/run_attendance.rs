//! The attendance block of a run page (card T-0149 part 3, spec ux/15 §9): where the run takes attendance
//! from, whether its sheet is confirmed and still the one it used, and what the sheet pays by itself.
//! [`of_run`] reads only: the last calculation and the sheets.
//!
//! T-0278 S0: while a sheet is open the block says who can confirm it, from the rights in the system
//! ([`attendance::sheet::waits_for`]), and [`remind`] tells them, at most once a Saudi day for a sheet.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use attendance::sheet::{
    AnsweredDay, SheetDifferenceStatus, SheetKey, SheetReminder, SheetStatus, SheetsWaitFor,
};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use kernel::{AppError, CivilDate, EmployeeRef, Timestamp};
use serde::Serialize;
use serde_json::json;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::attendance_month::{
    PayslipAttendance, Used, repeats_check, sheet_of_run, source_of_run, used_by_run,
};
use crate::group_rights::{GroupRight, on_run};
use crate::one_calculation::{Attempts, stands};
use crate::payslips::{CarryReason, Payslip, payslips_of};
use crate::runs::{load, not_open};
use crate::{Payroll, conflict};

/// Somebody reminded those who can confirm the attendance sheet of a run.
pub const RUN_ATTENDANCE_REMINDED: Action = Action::new("payroll.run.remind_attendance");

/// The most people `waits_for` names; `waits_for_count` counts all of them.
const MAX_NAMED: usize = 10;

/// How a run and the attendance of its month stand to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunAttendanceState {
    /// The run takes attendance as it is at the calculation, without a confirmed sheet.
    Live,
    /// By company setting attendance does not affect pay.
    None,
    /// A sheet is open: calculating is a trial, sending is refused, unless the run was calculated without the attendance of the people on
    /// it (`attendance_accepted`, T-0288). Of a run that was sent this way: the sheet is still open.
    Open,
    /// The sheet is confirmed and the run is not calculated yet.
    Ready,
    /// The run uses the confirmed sheet.
    Used,
    /// The sheet or the company's choice changed after the calculation: calculate again.
    Changed,
}

/// A sheet of the run's month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendanceSheet {
    pub legal_entity_id: Uuid,
    /// Set on the sheet of the pay group itself, when it counts other days than the calendar month (T-0288); null on the one of the
    /// legal entity. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_group_id: Option<Uuid>,
    /// The days the sheet judges: while it is OPEN these are the days that are not confirmed (T-0288). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub to: CivilDate,
    /// Who can confirm this one while it is OPEN, as in `waits_for` of the run: by employee code, at most 10 (T-0288). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub waits_for: Vec<EmployeeRef>,
    pub status: SheetStatus,
    /// Null while it is open.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub version_no: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_at: Option<Timestamp>,
    /// Null while it is open, and for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_by: Option<EmployeeRef>,
    /// Confirmed without effect: attendance changes no pay.
    pub without_effect: bool,
    /// Set when the whole sheet was left out on purpose although people punched: what this run does not take (T-0288). `without_effect`
    /// is true then too. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub left_out: Option<RunSheetLeftOut>,
}

/// The punches of a sheet that was left out as a whole (T-0288), of the people of this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSheetLeftOut {
    /// Those who punched on one of its days.
    pub people_with_punches: i64,
    /// Their days with a punch, those of everybody together.
    pub days_with_punches: i64,
}

/// The people of a run who stand on a sheet that is not confirmed, as it was last calculated (T-0288).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunUnconfirmedAttendance {
    /// How many.
    pub people: i64,
    /// By employee code, at most 10 of them.
    pub employees: Vec<EmployeeRef>,
    /// The mark of exactly these people and sheets: sent as `accept_unconfirmed` to calculate the run without their attendance, and again
    /// to send it.
    pub check: String,
    /// Overtime of theirs that the sheets show until now, accepted or not: a run that is sent this way does not pay it.
    pub overtime_minutes: i64,
}

/// Somebody chose to pay the people of open sheets without attendance (T-0288).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendanceAccepted {
    pub people: i64,
    /// The mark it was said about.
    pub check: String,
    pub at: Timestamp,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
}

/// Overtime of one person in the last calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendanceOvertime {
    pub employee: EmployeeRef,
    /// Accepted on the sheet; paid without an entry.
    pub accepted_minutes: i64,
    /// Entered by hand in this run; paid on top.
    pub entered_minutes: i64,
}

/// A difference of an earlier month in the last calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendanceDifference {
    pub employee: EmployeeRef,
    /// `YYYY-MM`: the month of the changed days.
    pub month: String,
    /// Halalas; below zero = taken from the salary.
    pub amount: i64,
    /// Halalas: the part for overtime when that month paid it by hand (T-0280). It is not in `amount`; below zero = he got more
    /// by hand than is right now. Not sent when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_hand: Option<i64>,
    /// Below zero: the date of the employee's written consent to this amount. Not sent without one (T-0229).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_on: Option<CivilDate>,
}

/// A difference against an employee that the last calculation did not take. It stays owed (T-0229).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunWaitingDifference {
    pub employee: EmployeeRef,
    /// `YYYY-MM`: the month of the changed days.
    pub month: String,
    /// Halalas, below zero: what would be taken.
    pub amount: i64,
    /// CONSENT_MISSING (record the date of his written consent with
    /// `/v1/payroll/runs/{run_id}/attendance-differences/consent`) or ART_93_HALF_WAGE_CAP (it does not fit into half of
    /// the wage due this month).
    pub reason: CarryReason,
}

/// A day on which a run keeps what its attendance difference is measured against, which may be another leave or none, instead of the leave
/// on record today: a salary takes the rest with the difference, or somebody answered it (T-0293).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunDayLeftAlone {
    pub employee: EmployeeRef,
    pub date: CivilDate,
    /// The answer on the difference of the day: PENDING = none yet, ADDED = a later salary takes it, IGNORED = HR left it,
    /// SETTLED_OUTSIDE = settled outside payroll.
    pub status: SheetDifferenceStatus,
}

/// The attendance of a payroll run (T-0149).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendance {
    /// What its pay group chose when the run was opened (T-0280), else what the company chooses; for a run that was sent, approved or locked: what it was calculated from.
    pub source: SheetAttendanceSource,
    pub state: RunAttendanceState,
    /// The sheet of the run's legal entity, and those of people who moved to it in the month. Empty unless the
    /// source is CONFIRMED_SHEET.
    pub sheets: Vec<RunAttendanceSheet>,
    /// Overtime from the sheet, by employee code: show it read-only beside the entries, and warn before another
    /// overtime entry of the same person. Empty before the first calculation.
    pub overtime: Vec<RunAttendanceOvertime>,
    /// People the sheet does not count: paid without any effect of attendance.
    pub left_out: Vec<EmployeeRef>,
    /// Differences of earlier months, by employee code.
    pub differences: Vec<RunAttendanceDifference>,
    /// Of a run that was opened again after its lock: the days of its month on which it does not count the leave on record today, because
    /// they have a difference about a leave (T-0293). It counts what that difference is measured against: none, or the leave as it was
    /// taken before (an unpaid leave that became sick leave, a leave that was taken back). By employee code and day. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub days_left_alone: Vec<RunDayLeftAlone>,
    /// Differences against employees that this run does not take yet, by employee code (T-0229).
    #[serde(default)]
    pub waiting_differences: Vec<RunWaitingDifference>,
    /// The mark of who may be paid twice in the last calculation, for what and how much: sent back as
    /// `accept_repeats` when HR finds this list right. Null when nobody is.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub repeats_check: Option<String>,
    /// While `state` is OPEN and the run can still be calculated: who can confirm the open sheets (T-0278), as the
    /// rights say: those who hold `time.sheet.confirm` for the legal entity, or, for a sheet its approval chain
    /// reviews, those who decide the request now. By employee code, at most 10, without users who have no employee
    /// record. Empty otherwise, and when nobody can. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub waits_for: Vec<EmployeeRef>,
    /// All of them, also those not named in `waits_for` (T-0278). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub waits_for_count: i64,
    /// The caller is one of them (T-0278). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub waits_for_you: bool,
    /// When they were last reminded (remindPayrollRunAttendance, or the reminder of the review's request); null when
    /// `waits_for_count` is 0, when nobody was, or when one of several open sheets had no reminder yet (T-0278).
    /// Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub reminded_at: Option<Timestamp>,
    /// Whose sheets are not confirmed (T-0288): of the last calculation while the run is open, and of a run that was sent without them as
    /// long as one of these sheets is open. Null when there is nobody. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub unconfirmed: Option<RunUnconfirmedAttendance>,
    /// Set when the last calculation took and paid nothing of attendance for them, because somebody said so (T-0288). What the sheet says
    /// about them when it is confirmed later becomes differences. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_accepted: Option<RunAttendanceAccepted>,
}

/// The reminder to confirm the attendance sheet of a run (T-0278).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendanceReminder {
    pub run_id: Uuid,
    pub reminded_at: Timestamp,
    /// How many people were told; somebody told about two sheets counts twice.
    pub recipient_count: i64,
}

/// Needs `payroll.run.read`. 404 unknown run.
pub async fn of_run(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunAttendance, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let mut attempts = Attempts::new();
    let (run, used, payslips) = loop {
        let run = attempts.run(&mut tx, run_id).await?;
        let used = used_by_run(&mut tx, run_id).await?;
        let payslips = payslips_of(&mut tx, run_id, None).await?;
        if stands(&mut tx, &run).await? {
            break (run, used, payslips);
        }
    };
    let open = run.status.is_open();
    let source = match used.sources.first() {
        Some(source) if !open => *source,
        _ => source_of_run(&mut tx, &run).await?,
    };
    let mut wanted: BTreeSet<SheetKey> = used.sheets.keys().copied().collect();
    wanted.insert(sheet_of_run(&run));
    // One read says which sheets pay may use and whom the others wait for.
    // Of a run that was sent without them: the sheets it waits for no more, as they are now (T-0288 S2d).
    let without = if run.unconfirmed_accepted.is_some() {
        crate::unconfirmed::open_sheets(&used)
    } else {
        BTreeSet::new()
    };
    let asked = if open { &wanted } else { &without };
    let sheets_now = attendance::sheet::for_pay(&mut tx, asked).await?;
    let in_force: HashMap<SheetKey, Uuid> = if open {
        let now = sheets_now.iter();
        now.filter_map(|(sheet, now)| Some((*sheet, now.in_force?)))
            .collect()
    } else {
        // What it used stays what it shows.
        let used = used.sheets.iter();
        let used = used.filter_map(|(sheet, version)| Some((*sheet, (*version)?)));
        let since = sheets_now.iter();
        used.chain(since.filter_map(|(sheet, now)| Some((*sheet, now.in_force?))))
            .collect()
    };
    let state = if open {
        state_of(source, &used, &wanted, &in_force)
    } else {
        // A sheet confirmed after it was sent changes nothing in it.
        let mut used = used.clone();
        used.sheets.retain(|sheet, _| !without.contains(sheet));
        state_of(source, &used, &wanted, &in_force)
    };
    let waits = if state == RunAttendanceState::Open {
        attendance::sheet::waits_for(&module.attendance, &mut tx, &sheets_now).await?
    } else {
        SheetsWaitFor::default()
    };

    let kept: Vec<(&Payslip, &PayslipAttendance)> = payslips
        .iter()
        .filter_map(|payslip| Some((payslip, payslip.facts.attendance.as_ref()?)))
        .filter(|(_, kept)| {
            kept.left_out
                || kept.overtime_minutes > 0
                || !kept.differences.is_empty()
                || !kept.waiting.is_empty()
        })
        .collect();
    let still = (open || state == RunAttendanceState::Open).then_some(&payslips[..]);
    let unconfirmed = crate::unconfirmed::of_payslips(still.unwrap_or_default())?;
    let accepted = crate::unconfirmed::accepted_of(&mut tx, run_id).await?;
    let named_ids = |found: &crate::unconfirmed::Unconfirmed| {
        let mut first = found.people.clone();
        first.truncate(MAX_NAMED);
        first
    };
    let unconfirmed_named = unconfirmed.as_ref().map(named_ids).unwrap_or_default();
    let versions: Vec<Uuid> = in_force.values().copied().collect();
    let crew: Vec<Uuid> = payslips.iter().map(|one| one.employee_id).collect();
    let mut left_alone: Vec<AnsweredDay> = Vec::new();
    if run.reopen_count > 0 && source == SheetAttendanceSource::ConfirmedSheet {
        for version in &versions {
            left_alone.extend(attendance::sheet::answered_days(&mut tx, *version, &crew).await?);
        }
        left_alone.retain(|day| day.leave_before() != day.leave_after());
    }
    let confirmations = attendance::sheet::confirmations(&mut tx, &versions).await?;
    let people: Vec<Uuid> = kept
        .iter()
        .map(|(payslip, _)| payslip.employee_id)
        .chain(confirmations.values().map(|version| version.confirmed_by))
        .chain(waits.members.iter().copied())
        .chain(unconfirmed_named.iter().copied())
        .chain(accepted.iter().map(|(_, by, _, _)| *by))
        .chain(left_alone.iter().map(|day| day.employee))
        .collect();
    let days =
        attendance::sheet::days_of(&module.attendance, &mut tx, wanted.iter().copied()).await?;
    let time = &module.attendance;
    let left_out = attendance::sheet::left_out_punches(time, &mut tx, &wanted, &crew).await?;
    let org = module.attendance.approvals.org.clone();
    let names = org.names(&mut tx, &people).await?;
    tx.commit().await?;

    if source != SheetAttendanceSource::ConfirmedSheet {
        wanted.clear();
    }
    let named = |members: &BTreeSet<Uuid>| {
        let members = members.iter().filter_map(|member| names.get(member));
        let mut named: Vec<EmployeeRef> = members.cloned().collect();
        named.sort_by(|a, b| a.employee_code.cmp(&b.employee_code));
        named.truncate(MAX_NAMED);
        named
    };
    let whole = (run.period_start.as_naive(), run.period_end.as_naive());
    let sheets = wanted.into_iter().map(|sheet| {
        let version = in_force.get(&sheet).and_then(|id| confirmations.get(id));
        let (from, to) = days.get(&sheet).copied().unwrap_or(whole);
        RunAttendanceSheet {
            legal_entity_id: sheet.of.entity,
            pay_group_id: sheet.of.group,
            from: CivilDate::from_naive(from),
            to: CivilDate::from_naive(to),
            waits_for: waits.by_sheet.get(&sheet).map(named).unwrap_or_default(),
            status: if version.is_some() {
                SheetStatus::Confirmed
            } else {
                SheetStatus::Open
            },
            version_no: version.map(|version| version.number),
            confirmed_at: version.map(|version| Timestamp::from_datetime(version.confirmed_at)),
            confirmed_by: version.and_then(|version| names.get(&version.confirmed_by).cloned()),
            without_effect: version.is_some_and(|version| version.without_effect),
            left_out: version.filter(|version| version.left_out).map(|_| {
                let punches = left_out.get(&sheet).copied().unwrap_or_default();
                RunSheetLeftOut {
                    people_with_punches: punches.people,
                    days_with_punches: punches.days,
                }
            }),
        }
    });
    let waits_for = named(&waits.members);
    let mut out = RunAttendance {
        source,
        state,
        sheets: sheets.collect(),
        overtime: Vec::new(),
        left_out: Vec::new(),
        differences: Vec::new(),
        days_left_alone: Vec::new(),
        waiting_differences: Vec::new(),
        repeats_check: repeats_check(&payslips)?,
        waits_for,
        waits_for_count: i64::try_from(waits.members.len()).unwrap_or(i64::MAX),
        waits_for_you: waits.members.contains(&caller.principal.membership_id),
        reminded_at: waits.reminded_at.map(Timestamp::from_datetime),
        unconfirmed: unconfirmed.map(|found| RunUnconfirmedAttendance {
            people: i64::try_from(found.people.len()).unwrap_or(i64::MAX),
            employees: unconfirmed_named
                .iter()
                .filter_map(|employee| names.get(employee).cloned())
                .collect(),
            check: found.check,
            overtime_minutes: found.overtime_minutes,
        }),
        attendance_accepted: accepted.map(|(at, by, people, check)| RunAttendanceAccepted {
            people: i64::from(people),
            check,
            at: Timestamp::from_datetime(at),
            by: names.get(&by).cloned(),
        }),
    };
    for day in left_alone {
        out.days_left_alone.push(RunDayLeftAlone {
            employee: names
                .get(&day.employee)
                .cloned()
                .ok_or_else(AppError::internal)?,
            date: CivilDate::from_naive(day.date),
            status: day.status,
        });
    }
    out.days_left_alone.sort_by(|a, b| {
        let key = |one: &RunDayLeftAlone| (one.employee.employee_code.clone(), one.date);
        key(a).cmp(&key(b))
    });
    for (payslip, kept) in kept {
        let employee = names
            .get(&payslip.employee_id)
            .ok_or_else(AppError::internal)?;
        if kept.overtime_minutes > 0 {
            out.overtime.push(RunAttendanceOvertime {
                employee: employee.clone(),
                accepted_minutes: kept.overtime_minutes,
                entered_minutes: payslip.facts.overtime_minutes,
            });
        }
        if kept.left_out {
            out.left_out.push(employee.clone());
        }
        for waiting in &kept.waiting {
            out.waiting_differences.push(RunWaitingDifference {
                employee: employee.clone(),
                month: waiting.difference.month.clone(),
                amount: waiting.difference.amount,
                reason: waiting.reason,
            });
        }
        for difference in &kept.differences {
            out.differences.push(RunAttendanceDifference {
                employee: employee.clone(),
                month: difference.month.clone(),
                amount: difference.amount,
                by_hand: (difference.by_hand != 0).then_some(difference.by_hand),
                consent_on: difference.consent_on,
            });
        }
    }
    Ok(out)
}

/// Tells whoever the open sheets of a run wait for, except the caller (T-0278). Needs `payroll.run.manage`. 404
/// unknown run; 409 `status` RUN_NOT_OPEN (not for a run that was sent without the sheet, T-0288); `sheet` SHEET_NOT_USED (the company does not pay from the confirmed
/// sheet) or SHEET_CONFIRMED; `reminder` REMINDED_RECENTLY (once a Saudi day for a sheet, whoever presses and from
/// whichever run); `month` NOT_OVER; `reminder` NOBODY_TO_REMIND. Audited; it changes nothing on the run.
pub async fn remind(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<RunAttendanceReminder, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::Prepare, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    // A run that was sent without the sheet still names it until somebody confirms it (T-0288 S2d).
    if !run.status.is_open() && run.unconfirmed_accepted.is_none() {
        return Err(not_open());
    }
    if source_of_run(&mut tx, &run).await? != SheetAttendanceSource::ConfirmedSheet {
        return Err(conflict(
            "This run is not paid from the confirmed attendance sheet, so there is nothing to confirm.",
            "sheet",
            "SHEET_NOT_USED",
        ));
    }
    let used = used_by_run(&mut tx, run_id).await?;
    let mut wanted: BTreeSet<SheetKey> = used.sheets.keys().copied().collect();
    wanted.insert(sheet_of_run(&run));

    let member = caller.principal.membership_id;
    let mut sent: Option<(DateTime<Utc>, u64)> = None;
    let mut refused = BTreeSet::new();
    // In the order of the keys: two presses never lock two sheets the other way round.
    for sheet in wanted {
        match attendance::sheet::remind(&module.attendance, &mut tx, member, sheet).await? {
            SheetReminder::Sent { at, recipients } => {
                let (first, told) = sent.unwrap_or((at, 0));
                sent = Some((first, told + recipients));
            }
            SheetReminder::Confirmed => {}
            SheetReminder::AlreadyToday => {
                refused.insert(Refused::RemindedRecently);
            }
            SheetReminder::NotOver => {
                refused.insert(Refused::NotOver);
            }
            SheetReminder::Nobody => {
                refused.insert(Refused::Nobody);
            }
        }
    }
    // Nothing was sent: what the transaction wrote (the row of a sheet nobody touched) goes with the error.
    let Some((at, recipients)) = sent else {
        return Err(refused
            .first()
            .copied()
            .unwrap_or(Refused::Confirmed)
            .error());
    };
    let recipient_count = i64::try_from(recipients).unwrap_or(i64::MAX);
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_ATTENDANCE_REMINDED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({ "month": run.month, "recipient_count": recipient_count })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(RunAttendanceReminder {
        run_id,
        reminded_at: Timestamp::from_datetime(at),
        recipient_count,
    })
}

/// Why nobody was told; the first one that applies is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Refused {
    RemindedRecently,
    NotOver,
    Nobody,
    Confirmed,
}

impl Refused {
    fn error(self) -> AppError {
        let (message, field, code) = match self {
            Refused::RemindedRecently => (
                "A reminder about this attendance sheet was already sent today.",
                "reminder",
                "REMINDED_RECENTLY",
            ),
            Refused::NotOver => (
                "The days of this attendance sheet are not over, so nobody can confirm it yet.",
                "month",
                "NOT_OVER",
            ),
            Refused::Nobody => (
                "There is nobody else who can confirm this attendance sheet.",
                "reminder",
                "NOBODY_TO_REMIND",
            ),
            Refused::Confirmed => (
                "The attendance sheet of this run is already confirmed.",
                "sheet",
                "SHEET_CONFIRMED",
            ),
        };
        conflict(message, field, code)
    }
}

fn state_of(
    source: SheetAttendanceSource,
    used: &Used,
    wanted: &BTreeSet<SheetKey>,
    in_force: &HashMap<SheetKey, Uuid>,
) -> RunAttendanceState {
    let sheet = source == SheetAttendanceSource::ConfirmedSheet;
    if sheet && wanted.iter().any(|sheet| !in_force.contains_key(sheet)) {
        return RunAttendanceState::Open;
    }
    if !used.only(source) || (sheet && used.moved(in_force)) {
        return RunAttendanceState::Changed;
    }
    match source {
        SheetAttendanceSource::Live => RunAttendanceState::Live,
        SheetAttendanceSource::None => RunAttendanceState::None,
        SheetAttendanceSource::ConfirmedSheet if used.sources.is_empty() => {
            RunAttendanceState::Ready
        }
        SheetAttendanceSource::ConfirmedSheet => RunAttendanceState::Used,
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    #[test]
    fn the_state_says_what_to_do_next() {
        use SheetAttendanceSource::{ConfirmedSheet, Live, None as Nothing};
        let november = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let key = SheetKey::of_entity(Uuid::nil(), november);
        let version = Uuid::from_u128(1);
        let wanted = BTreeSet::from([key]);
        let used = |source: Option<SheetAttendanceSource>, version: Option<Uuid>| Used {
            sources: source.into_iter().collect(),
            sheets: if source == Some(ConfirmedSheet) {
                HashMap::from([(key, version)])
            } else {
                HashMap::new()
            },
        };
        let open = HashMap::new();
        let confirmed = HashMap::from([(key, version)]);
        let sheet = Some(ConfirmedSheet);
        for (source, used, in_force, expected) in [
            (
                Live,
                used(Some(Live), None),
                &open,
                RunAttendanceState::Live,
            ),
            (Live, used(sheet, None), &open, RunAttendanceState::Changed),
            (Nothing, used(None, None), &open, RunAttendanceState::None),
            (
                ConfirmedSheet,
                used(sheet, None),
                &open,
                RunAttendanceState::Open,
            ),
            (
                ConfirmedSheet,
                used(sheet, Some(version)),
                &open,
                RunAttendanceState::Open,
            ),
            (
                ConfirmedSheet,
                used(None, None),
                &confirmed,
                RunAttendanceState::Ready,
            ),
            (
                ConfirmedSheet,
                used(sheet, None),
                &confirmed,
                RunAttendanceState::Changed,
            ),
            (
                ConfirmedSheet,
                used(Some(Live), None),
                &confirmed,
                RunAttendanceState::Changed,
            ),
            (
                ConfirmedSheet,
                used(sheet, Some(version)),
                &confirmed,
                RunAttendanceState::Used,
            ),
        ] {
            assert_eq!(state_of(source, &used, &wanted, in_force), expected);
        }
    }
}
