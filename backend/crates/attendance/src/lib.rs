//! Layer 3 module `time` (architecture/module-boundaries.md), crate `attendance` (the crates.io
//! `time` crate already has that name in the lock file). Card T-0120, migration 0019.
//!
//! - [`shifts`] — the company's shifts (hours, grace, work days) and their assignment to employees
//!   or org units; [`shifts::resolve`] finds the shift of an employee on a date;
//! - [`punches`] — check-in / check-out records: entered by HR, or imported from the common
//!   biometric export file ([`csv_import`]: employee code, timestamp, in/out);
//! - [`compute`] — the pure day arithmetic (present, late minutes, early leave, absent, on leave,
//!   weekend, holiday) and the totals;
//! - [`report`] — the daily attendance of an employee and the monthly summary, computed on read;
//! - [`corrections`] — a correction of one day's check-in / check-out through the approvals engine
//!   (request type `attendance_correction`), applied by the worker job in [`decision`];
//! - [`demo`] — synthetic demo data (local demo only).
//!
//! Leave and public holidays belong to the `leave` module, which depends on this one (not the other
//! way round): they come in through the [`AbsenceCalendar`] port that `leave` implements and the
//! binaries wire in. Every API service opens the caller's tenant transaction and checks its
//! permission FIRST (scoped on the employee through the people directory), and audits every write in
//! the same transaction. People data comes only through `people::directory`.

//!
//! Card T-0144 (spec ux/07): [`patterns`] (work patterns: multi-period FIXED / OPEN hours-only,
//! tolerances, overtime counting, Ramadan times, dated versions), [`book`] (resolution: temporary ›
//! standing › org unit › default, drafts never count), [`roster`] (draft → publish, my schedule)
//! and [`rules`] (special cases: punch exemption, Ramadan reduced hours). A locked payroll month
//! comes in through the [`PayrollLocks`] port that `payroll` implements.
//!
//! Card T-0149 (spec ux/15): [`sheet`], the monthly attendance sheet of a legal entity: exceptions,
//! decisions that keep the facts they were based on, exclusions and the manager's opinion.
//!
//! Card T-0207: [`short_absence`], hours away inside a work day through the approvals engine (request
//! type `short_absence`); approved, the sheet does not count them. [`overtime_request`], overtime asked
//! for before or after the work (`overtime_request`); approved, the sheet offers HR its minutes.
//!
//! Card T-0242: [`punch_location`], location policies of the employee's own check-in / check-out (the PUNCH_LOCATION
//! kind of [`policies`]), location groups, per-employee overrides and the place decision; [`self_punch`], the punch
//! itself (slice 2), its status, the privacy notice acknowledgement and HR's read of a kept position; [`devices`], device
//! binding of the phone channel (slice 3): the gate of phone requests, binding requests (`time.device_binding`) and HR's
//! list and release.
//!
//! Card T-0249 S2 (+ hardening of #709): `zones`, the time zone of each person's work location; every local
//! date of a person (the judged day, the live board, short absences, corrections, self check-in, sheet
//! differences) is read through it.
//!
//! Card T-0262 S1: [`roster_view`], the planner's filters, grouping and day counters of the roster;
//! [`roster_check`], the conflict check across days before publishing (legal conflicts block).

pub mod book;
pub mod compute;
pub mod corrections;
pub mod csv_import;
pub mod decision;
pub mod demo;
pub mod devices;
pub mod half_leave;
pub mod now;
pub mod outside;
pub mod overtime_request;
pub mod patterns;
pub mod policies;
pub mod punch_export;
pub mod punch_location;
pub mod punch_reminders;
pub mod punches;
pub mod report;
pub mod retention;
pub mod roster;
pub mod roster_check;
pub mod roster_import;
pub mod roster_requests;
pub mod roster_view;
pub mod rules;
pub mod self_punch;
pub mod sheet;
pub mod shifts;
pub mod short_absence;
pub mod trips;
pub(crate) mod zones;

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef, Target};
use approvals::Approvals;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use chrono::NaiveDate;
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use people::directory::{EmployeeFacts, PeopleDirectory};
use uuid::Uuid;

/// View shifts, punches, attendance and corrections of people in scope.
pub const ATTENDANCE_READ: Permission = Permission::new("time.attendance.read");
/// Record punches by hand and import punch files.
pub const PUNCH_MANAGE: Permission = Permission::new("time.punch.manage");
/// Manage shifts and shift assignments.
pub const SHIFT_MANAGE: Permission = Permission::new("time.shift.manage");
/// Request a correction for oneself.
pub const CORRECTION_SUBMIT: Permission = Permission::new("time.correction.submit");
/// Request a correction for another employee in scope.
pub const CORRECTION_SUBMIT_ON_BEHALF: Permission =
    Permission::new("time.correction.submit_on_behalf");
/// View the roster of people in scope (T-0144).
pub const ROSTER_READ: Permission = Permission::new("time.roster.read");
/// Change the roster of people in scope as a draft.
pub const ROSTER_ASSIGN: Permission = Permission::new("time.roster.assign");
/// Publish and unpublish the roster of people in scope.
pub const ROSTER_PUBLISH: Permission = Permission::new("time.roster.publish");
/// Change the schedule of past days of people in scope.
pub const ROSTER_CHANGE_PAST: Permission = Permission::new("time.roster.change_past");
/// Manage punch exemptions and Ramadan reduced hours of people in scope.
pub const EXEMPTION_MANAGE: Permission = Permission::new("time.exemption.manage");
/// Give an opinion on the monthly sheet for people in scope (T-0149, spec ux/15 §2).
pub const SHEET_REVIEW: Permission = Permission::new("time.sheet.review");
/// Decide the exceptions and differences of the monthly sheet for people in scope.
pub const SHEET_MANAGE: Permission = Permission::new("time.sheet.manage");
/// Confirm and reopen the monthly sheet.
pub const SHEET_CONFIRM: Permission = Permission::new("time.sheet.confirm");
/// Check in and out oneself where the location policy allows (T-0242 slice 2).
pub const PUNCH_SELF: Permission = Permission::new("time.punch.self");
/// Read the kept coordinates of a punch of people in scope (T-0242 slice 2; HR admin only, every read audited).
pub const POSITION_READ: Permission = Permission::new("time.punch_position.read");
/// List and release the bound phones of people in scope, and change the device binding mode (T-0242 slice 3).
pub const DEVICE_MANAGE: Permission = Permission::new("time.device.manage");

const EVERYONE: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
    DefaultRole::Employee,
];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0019.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: ATTENDANCE_READ,
        description: "View shifts, punches, attendance and corrections of people in scope",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: PUNCH_MANAGE,
        description: "Record punches by hand and import punch files for people in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: SHIFT_MANAGE,
        description: "Manage shifts and shift assignments",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: CORRECTION_SUBMIT,
        description: "Request an attendance correction for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: CORRECTION_SUBMIT_ON_BEHALF,
        description: "Request an attendance correction for another employee in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: ROSTER_READ,
        description: "View the roster of people in scope",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
        ],
    },
    PermissionDef {
        permission: ROSTER_ASSIGN,
        description: "Change the roster of people in scope as a draft",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: ROSTER_PUBLISH,
        description: "Publish and unpublish the roster of people in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: ROSTER_CHANGE_PAST,
        description: "Change the schedule of past days of people in scope",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: EXEMPTION_MANAGE,
        description: "Manage punch exemptions and Ramadan reduced hours of people in scope",
        roles: &[DefaultRole::HrAdmin],
    },
    // T-0149 (migration 0039): checked by the sheet services of parts 2a and 2b.
    PermissionDef {
        permission: SHEET_REVIEW,
        description: "Give an opinion on the monthly attendance sheet for people in scope",
        roles: &[DefaultRole::Manager],
    },
    PermissionDef {
        permission: SHEET_MANAGE,
        description: "Decide exceptions and differences of the monthly attendance sheet for people in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: SHEET_CONFIRM,
        description: "Confirm and reopen the monthly attendance sheet",
        roles: &[DefaultRole::HrAdmin],
    },
    // T-0242 slice 2 (migration 0079). Every role may punch himself: his location policy decides where and how.
    PermissionDef {
        permission: PUNCH_SELF,
        description: "Check in and out oneself where the location policy allows",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: POSITION_READ,
        description: "View the kept coordinates of punches of people in scope",
        roles: &[DefaultRole::HrAdmin],
    },
    // T-0242 slice 3 (migration 0080).
    PermissionDef {
        permission: DEVICE_MANAGE,
        description: "Manage the bound phones of employees in scope and the device binding mode",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// The approvals request type of attendance corrections.
pub const APPROVAL_TYPE_CODE: &str = "attendance_correction";
/// The module name in the approvals events.
pub const MODULE: &str = "time";

/// The built-in approvals type with the default chain: direct manager (2 days, then escalate) →
/// HR administrator (card T-0120 D6).
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "تصحيح حضور",
        name_en: "Attendance correction",
        default_steps: vec![
            StepSpec {
                actor: StepActor::DirectManager,
                membership_id: None,
                role_code: None,
                manager_level: Some(1),
                sla_days: 2,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
                reassign_to_membership_id: None,
            },
            StepSpec {
                actor: StepActor::Role,
                membership_id: None,
                role_code: Some(DefaultRole::HrAdmin.code().to_owned()),
                manager_level: None,
                sla_days: 0,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
                reassign_to_membership_id: None,
            },
        ],
    }
}

/// The future returned by [`AbsenceCalendar`].
pub type CalendarFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, AppError>> + Send + 'a>>;

/// One APPROVED leave of an employee (inclusive civil dates).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaveSpan {
    pub employee_id: Uuid,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub leave_type_code: String,
    /// A half-day leave (T-0253 S2): which half of the one date, and its clock window. None = whole days.
    pub half: Option<half_leave::LeaveHalf>,
}

/// A leave request that still waits for approval (inclusive civil dates). It excuses nothing: the
/// monthly sheet shows it beside an absence (T-0149, spec ux/15 G11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingLeave {
    pub id: Uuid,
    pub approval_request_id: Option<Uuid>,
    pub employee_id: Uuid,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub leave_type_code: String,
}

/// The public holidays of some employees over some dates (T-0254 S4): those of the whole company, and
/// those of each employee's own work location, area or org unit. Only holidays HR confirmed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HolidayDates {
    /// The holidays of everybody.
    pub everyone: BTreeSet<NaiveDate>,
    /// Per employee: the holidays of his own places only (not repeated from `everyone`).
    pub own: std::collections::HashMap<Uuid, BTreeSet<NaiveDate>>,
}

impl HolidayDates {
    /// Is `date` a public holiday of `employee`?
    pub fn on(&self, employee: Uuid, date: NaiveDate) -> bool {
        self.everyone.contains(&date)
            || self
                .own
                .get(&employee)
                .is_some_and(|dates| dates.contains(&date))
    }
}

/// What one reader may see of the leave types of a read (T-0247, T-0178 R8): a leave of a private type (Iddah,
/// newborn care, dialysis, a company type marked private) shows as [`LeaveMask::PRIVATE`] to every reader outside
/// the employee herself and the holders of `leave.paper.open` with her in scope. Built by
/// [`AbsenceCalendar::leave_mask`] for the leaves the read found, and applied at the read edge only: what is stored
/// and what payroll reads ([`LeaveSpan`], [`PendingLeave`], `time_sheet_days`) keep the real code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaveMask {
    /// Per employee: the leave type codes the reader may not see.
    hidden: std::collections::HashMap<Uuid, BTreeSet<String>>,
}

impl LeaveMask {
    /// The code a reader outside the circle sees (shown as "Leave").
    pub const PRIVATE: &'static str = "private";

    /// A mask that hides these (employee, code) pairs.
    pub fn hiding(hidden: impl IntoIterator<Item = (Uuid, String)>) -> Self {
        let mut mask = LeaveMask::default();
        for (employee, code) in hidden {
            mask.hidden.entry(employee).or_default().insert(code);
        }
        mask
    }

    /// The code the reader sees for a leave of `employee` of type `code`.
    pub fn shown<'s>(&self, employee: Uuid, code: &'s str) -> &'s str {
        if self
            .hidden
            .get(&employee)
            .is_some_and(|codes| codes.contains(code))
        {
            Self::PRIVATE
        } else {
            code
        }
    }

    /// [`Self::shown`] of an optional code, owned.
    pub fn shown_owned(&self, employee: Uuid, code: Option<&str>) -> Option<String> {
        code.map(|code| self.shown(employee, code).to_owned())
    }
}

/// The reader's mask for the leaves `leaves` (employee, code) of a read: no call when there is none.
pub(crate) async fn leave_mask(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    mut leaves: Vec<(Uuid, String)>,
) -> Result<LeaveMask, AppError> {
    leaves.sort_unstable();
    leaves.dedup();
    if leaves.is_empty() {
        return Ok(LeaveMask::default());
    }
    calendar.leave_mask(tx, caller, &leaves).await
}

/// `spans` as `caller` may see them (T-0247), for a read that only shows them.
pub(crate) async fn mask_spans(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    spans: &mut [LeaveSpan],
) -> Result<(), AppError> {
    let leaves = spans
        .iter()
        .map(|span| (span.employee_id, span.leave_type_code.clone()))
        .collect();
    let mask = leave_mask(calendar, tx, caller, leaves).await?;
    for span in spans {
        if mask.shown(span.employee_id, &span.leave_type_code) == LeaveMask::PRIVATE {
            span.leave_type_code = LeaveMask::PRIVATE.to_owned();
        }
    }
    Ok(())
}

/// Leave and public holidays as attendance sees them. Implemented by the `leave` module (which
/// depends on `time`), read in the caller's tenant transaction.
pub trait AbsenceCalendar: Send + Sync {
    /// The public holidays of the whole company between `from` and `to` (inclusive). A holiday of chosen
    /// places only is not among them: a reader that knows the employees asks [`Self::holidays_of`].
    fn holidays<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>>;

    /// The public holidays of `employees` between `from` and `to` (inclusive): the company's and those of
    /// their own places (T-0254 S4). Only the company's unless the implementation knows scoped holidays.
    fn holidays_of<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, HolidayDates> {
        Box::pin(async move {
            Ok(HolidayDates {
                everyone: self.holidays(tx, from, to).await?,
                own: std::collections::HashMap::new(),
            })
        })
    }

    /// The APPROVED leave of `employees` that overlaps `from..=to`.
    fn approved_leave<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>>;

    /// [`Self::approved_leave`] as it was in force at `at`: also what was taken back since, without what was approved since. Today's leave
    /// unless the implementation knows the past.
    fn leave_in_force<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        (from, to): (NaiveDate, NaiveDate),
        _at: chrono::DateTime<chrono::Utc>,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        self.approved_leave(tx, employees, from, to)
    }

    /// The leave requests of `employees` that wait for approval and overlap `from..=to` (none
    /// unless the implementation knows them).
    fn pending_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<PendingLeave>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// The share of the daily wage (basis points, 10000 = the whole day) that `date` loses as a day of a leave
    /// of type `code`, with the leaves in force at `at` (None = now). 0 unless the implementation knows more.
    fn lost_share<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employee: Uuid,
        _date: NaiveDate,
        _code: &'a str,
        _at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> CalendarFuture<'a, i32> {
        Box::pin(async { Ok(0) })
    }

    /// What `caller` may see of the leave types of `leaves` (employee, code) (T-0247): the private types are read
    /// from the leave module's data, and whether the caller is in the circle once per employee. Hides nothing unless
    /// the implementation knows private types.
    fn leave_mask<'a, 'c: 'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _caller: &'a Caller<'c>,
        _leaves: &'a [(Uuid, String)],
    ) -> CalendarFuture<'a, LeaveMask> {
        Box::pin(async { Ok(LeaveMask::default()) })
    }
}

/// No holidays and no leave (tests, and a deployment without the leave module).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAbsences;

impl AbsenceCalendar for NoAbsences {
    fn holidays<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async { Ok(BTreeSet::new()) })
    }

    fn approved_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// Locked payroll months as attendance sees them (T-0144 D4: a day inside a locked payroll month
/// never changes its schedule). Implemented by the `payroll` module (which depends on `time`).
pub trait PayrollLocks: Send + Sync {
    /// A LOCKED payroll run of one of `legal_entities` covers a day of `from..=to`.
    fn locked<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        legal_entities: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, bool>;

    /// A LOCKED payroll run that pays one of `employees`, who belong to `legal_entities`, covers a day of `from..=to` (T-0288). An
    /// implementation that knows no pay groups answers for the legal entities.
    fn locked_of<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        legal_entities: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, bool> {
        self.locked(tx, legal_entities, from, to)
    }

    /// The pay run of `legal_entity` and the month that starts on `month`, the furthest one (T-0149).
    /// `hold` keeps the run from moving until the caller's transaction ends; 409 `PAYROLL_BUSY`
    /// (field `month`) while the run is being processed. None unless the implementation knows runs.
    fn run_state<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _legal_entity: Uuid,
        _month: NaiveDate,
        _hold: bool,
    ) -> CalendarFuture<'a, sheet::SheetPayRunState> {
        Box::pin(async { Ok(sheet::SheetPayRunState::None) })
    }

    /// [`PayrollLocks::run_state`] of the runs that take their attendance from the sheet `of` (T-0288 S2): of a pay group the run of that
    /// group, of a legal entity every run but those of groups with a sheet of their own.
    fn sheet_run_state<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        of: sheet::SheetOf,
        month: NaiveDate,
        hold: bool,
    ) -> CalendarFuture<'a, sheet::SheetPayRunState> {
        self.run_state(tx, of.entity, month, hold)
    }

    /// Who was paid without the attendance of the sheet `of`: his run was sent before it was confirmed (T-0288 S2d). The runs that read
    /// it are held until the transaction ends, so none is sent meanwhile; 409 `PAYROLL_BUSY` (field `month`) while one is being
    /// processed. Nobody unless the implementation knows runs.
    fn paid_without<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _of: sheet::SheetOf,
        _month: NaiveDate,
    ) -> CalendarFuture<'a, sheet::PaidWithout> {
        Box::pin(async { Ok(sheet::PaidWithout::default()) })
    }

    /// When the leave of `employees` was taken for the month of the sheet `of` (T-0293): at the lock of their run, and again by a correction
    /// of the payslip that took another leave. Whoever is missing was never paid for good. `hold` keeps the runs that read the sheet until the transaction ends, so none
    /// is locked or corrected meanwhile; 409 `PAYROLL_BUSY` (field `month`) while one is being processed, or when one was after the
    /// transaction began. Nobody unless the implementation knows runs.
    fn leave_taken<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _of: sheet::SheetOf,
        _month: NaiveDate,
        _employees: &'a [Uuid],
        _hold: bool,
    ) -> CalendarFuture<'a, std::collections::HashMap<Uuid, sheet::LeaveTaken>> {
        Box::pin(async { Ok(std::collections::HashMap::new()) })
    }

    /// The pay groups with a sheet of their own for the month that starts on `month`, and who stands where because of them (T-0288
    /// S2). Empty unless the implementation knows pay groups: then everybody stands on the sheet of his legal entity.
    fn sheet_places<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _month: NaiveDate,
    ) -> CalendarFuture<'a, sheet::SheetPlaces> {
        Box::pin(async { Ok(sheet::SheetPlaces::default()) })
    }

    /// The sheets of pay groups whose named reviewer is `member` (T-0288 S2b): he reads, decides and confirms them as if he had the
    /// permissions for the people on them. None unless the implementation knows pay groups.
    fn reviewed_by<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _member: Uuid,
    ) -> CalendarFuture<'a, Vec<sheet::SheetOf>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// The named reviewer of the sheets of the pay group `group` (T-0288 S2b), while he is an active member.
    fn reviewer_of<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _group: Uuid,
    ) -> CalendarFuture<'a, Option<Uuid>> {
        Box::pin(async { Ok(None) })
    }

    /// Where payroll takes the attendance of `employee` from in the month that starts on `month` (T-0280 S1). None unless
    /// the implementation knows pay groups: then the company's setting counts.
    fn attendance_source<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _legal_entity: Uuid,
        _month: NaiveDate,
        _employee: Uuid,
    ) -> CalendarFuture<'a, Option<tenancy::settings::SheetAttendanceSource>> {
        Box::pin(async { Ok(None) })
    }

    /// What the pay groups of `employees` state now about minutes and missing punches, for the month that starts on `month`
    /// (T-0280 S3i). Who is missing follows the company. None unless the implementation knows pay groups.
    fn sheet_switches<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _month: NaiveDate,
        _employees: &'a [Uuid],
    ) -> CalendarFuture<'a, Option<sheet::SwitchesOf>> {
        Box::pin(async { Ok(None) })
    }

    /// Whether a payslip of `employee` holds the ADDED difference `difference` (T-0231 slice 2). Every pay run of
    /// `legal_entity` from the month that starts on `from` on that is not locked is held until the caller's transaction
    /// ends, so none of them takes the difference meanwhile; 409 `PAYROLL_BUSY` (field `month`) while one is being
    /// processed. Free unless the implementation knows runs.
    fn difference_holder<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _legal_entity: Uuid,
        _from: NaiveDate,
        _employee: Uuid,
        _difference: Uuid,
    ) -> CalendarFuture<'a, sheet::DifferenceHolder> {
        Box::pin(async { Ok(sheet::DifferenceHolder::Free) })
    }

    /// Those of `differences` that a final settlement has which was sent or confirmed (T-0290): until it is a draft again, nobody decides
    /// them on their sheet and the sheet is not reopened. It claims them under the lock of their legal entity, which the caller holds. None
    /// unless the implementation knows settlements.
    fn in_settlement<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _differences: &'a [Uuid],
    ) -> CalendarFuture<'a, Vec<Uuid>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// The days `from..=to` (None = open) of `employee` are judged or deducted by another rule from now on: every calculated pay
    /// run of his with one of them has to be calculated again (T-0284). 409 `PAYROLL_BUSY` (field `month`) while one is being
    /// processed; the transaction stays usable then. A run that was sent is not touched.
    fn attendance_changed<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employee: Uuid,
        _from: NaiveDate,
        _to: Option<NaiveDate>,
    ) -> CalendarFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

/// What a confirmed sheet needs to judge a day again: the leave, and when payroll took it.
pub type SheetPorts<'a> = (&'a dyn AbsenceCalendar, &'a dyn PayrollLocks);

/// No payroll (tests, and a deployment without the payroll module).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPayrollLocks;

impl PayrollLocks for NoPayrollLocks {
    fn locked<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _legal_entities: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }
}

/// The module: database, the approvals engine (with the people directory), the clock, the leave
/// calendar and the payroll locks.
#[derive(Clone)]
pub struct Attendance {
    pub database: Database,
    pub approvals: Approvals,
    pub calendar: Arc<dyn AbsenceCalendar>,
    pub payroll_locks: Arc<dyn PayrollLocks>,
}

impl Attendance {
    /// Leave and payroll, as the confirmed sheets ask them ([`sheet::fact_changed`]).
    pub fn ports(&self) -> SheetPorts<'_> {
        (self.calendar.as_ref(), self.payroll_locks.as_ref())
    }

    pub fn new(
        database: Database,
        clock: Arc<dyn Clock>,
        calendar: Arc<dyn AbsenceCalendar>,
    ) -> Self {
        Attendance {
            approvals: Approvals::new(database.clone(), Arc::new(PeopleDirectory), clock),
            database,
            calendar,
            payroll_locks: Arc::new(NoPayrollLocks),
        }
    }

    /// The payroll module's locked months (the binaries wire `payroll`'s implementation).
    pub fn with_payroll_locks(mut self, locks: Arc<dyn PayrollLocks>) -> Self {
        self.payroll_locks = locks;
        self
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.approvals.clock.now())
    }

    pub fn now(&self) -> chrono::DateTime<chrono::Utc> {
        self.approvals.clock.now()
    }
}

/// Seeds the company's attendance setup the first time it is used: a default shift (08:00–17:00,
/// 15 minutes grace, the company's working days) when the company has no shift at all, and the
/// approvals types `attendance_correction`, `short_absence`, `overtime_request`, `time.device_binding` and
/// `attendance_review` with their default chains.
/// Runs in the caller's transaction; concurrent first uses are safe (unique keys + ON CONFLICT).
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let present: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM time_shifts WHERE tenant_id = $1)")
            .bind(tenant)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check attendance setup"))?;
    if !present {
        let weekend = tenancy::current_settings(tx).await?.weekend_days;
        let work_days: Vec<i16> = (1..=7u8)
            .filter(|day| !weekend.contains(day))
            .map(i16::from)
            .collect();
        // The T-0120 rule (one grace for both sides, 4 h / 8 h window, no cut-off): the results of
        // a company seeded before and after T-0144 are the same.
        sqlx::query(
            "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, grace_minutes, \
             work_days, is_default, late_grace_minutes, early_leave_grace_minutes, check_in_opens_before, \
             check_in_closes_after, check_out_closes_after) VALUES ($1, 'DEFAULT', 'الدوام الرسمي', \
             'Standard shift', TIME '08:00', TIME '17:00', 15, $2, true, 15, 15, 240, NULL, 480) \
             ON CONFLICT DO NOTHING",
        )
        .bind(tenant)
        .bind(work_days)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed default shift"))?;
    }
    approvals::config::ensure_builtin_type(tx, &approval_type()).await?;
    approvals::config::ensure_builtin_type(tx, &short_absence::approval_type()).await?;
    approvals::config::ensure_builtin_type(tx, &overtime_request::approval_type()).await?;
    approvals::config::ensure_builtin_type(tx, &devices::binding_type()).await?;
    approvals::config::ensure_builtin_type(tx, &sheet::review_type()).await
}

/// The employee (404 when unknown) and the access target to scope a check on him.
pub(crate) async fn employee_target(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Option<(EmployeeFacts, Target)>, AppError> {
    let Some(facts) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(None);
    };
    let subject = people::directory::subject_of_employee(tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    Ok(Some((facts, Target::Subject(subject))))
}

/// Permission `permission` on `employee_id`: 403 when the caller holds it nowhere (no hint whether
/// the employee exists), then 404 for an unknown employee, then 403 when out of scope.
pub(crate) async fn require_on_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: Uuid,
) -> Result<EmployeeFacts, AppError> {
    caller.grants(tx, permission).await?;
    let (facts, target) = employee_target(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    caller.require_for(tx, permission, &target).await?;
    Ok(facts)
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "attendance statement failed"
        );
        AppError::from(error)
    }
}

pub(crate) fn field_error(field: impl Into<String>, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.to_owned(),
    }
}

pub(crate) fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![field_error(field, code)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "time")
        );
    }

    #[test]
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }
}
