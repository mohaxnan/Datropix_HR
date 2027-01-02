//! The attendance sheet of a settlement (T-0290 S-SHEET, migration 0170; T-0326, 0190): the last days of a leaver, decided by whoever
//! confirms attendance. It has two ways out, and after either the settlement goes on:
//!
//! - **Confirmed**: the settlement counts what these days add and what they take.
//! - **Dismissed**, with a reason: the settlement goes on WITHOUT these days, neither added nor deducted. What is left out is kept, and the
//!   settlement says it in every state ([`ATTENDANCE_LEFT_OUT`]). Overtime that is in no amount is said as well
//!   ([`ATTENDANCE_OVERTIME_UNPAID`]), and whoever dismisses must have seen it.
//!
//! - **Who asks**: HR by hand; and the system itself while the company wants a sheet for every final settlement (`final_needs_sheet`): when a
//!   settlement is made, when a recalculation finds days that fit no decision, and for the drafts that exist when the condition is turned
//!   on ([`crate::settlement_sheet_job`]). Then the settlement is sent only once its sheet is decided.
//! - **Which days**: those up to the last working day that no confirmed monthly sheet has and no locked run paid
//!   ([`payroll::for_settlement::unreviewed_days`]). No such day = nothing to review, and the company's condition is met.
//! - It is a record of the settlement, no second payroll sheet: it confirms no day for a payroll run.
//! - **Who decides**: `time.sheet.confirm` covering the person, or the reviewer his pay group names; never himself and never whoever asked,
//!   the account owner excepted. When nobody else can, the request can be handed to one person who may read his attendance, so nothing gets
//!   stuck.
//! - **Changed since**: a decision keeps a digest of each day. A day that is recorded otherwise today, one that is new, or another
//!   last working day shows as `changed`. While the settlement is a draft the decision then no longer satisfies the condition. Once it was
//!   sent nothing is taken back: the settlement says it to whoever reads or decides it. A paid settlement says nothing of it.
//! - A dismissal from before 0190 kept no days and meant "not now": it shows as NOT_ASKED, leaves nothing out and can be asked for again.
//! - The days are shown to people who read attendance or settlements; no amount of the settlement is in any answer here.
//! - The reason of a dismissal is free text: never logged, never in the audit log. The audit log has no day either.

use std::collections::{BTreeMap, HashMap, HashSet};

use access::{AccessDenied, Caller};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, Timestamp};
use leave::calendar::LeaveCalendar;
use payroll::for_settlement::{
    self, LeaverDay, LeaverDays, LeaverRequestKind, SheetDifferenceCause,
};
use payroll::last_salary::{KeptSalaryMonth, SettlementSalaryAttendance};
use payroll::open_differences::MonthAndDay;
use payroll::pay_groups::PayGroup;
use payroll::settlement_differences::SettlementDifferenceState;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::exit_cases::ExitCasePlace;
use crate::settlement_amounts::{draft_for, record, refuse_own};
use crate::settlement_makers::is_account_owner;
use crate::settlement_settings::needs_sheet;
use crate::settlements::{self, Settlement, SettlementStatus};
use crate::{Eos, SETTLEMENT_MANAGE, SETTLEMENT_READ, conflict, invalid, query_failed};

pub const SHEET_ASKED: Action = Action::new("eos.settlement.sheet_ask");
pub const SHEET_CONFIRMED: Action = Action::new("eos.settlement.sheet_confirm");
pub const SHEET_DISMISSED: Action = Action::new("eos.settlement.sheet_dismiss");
pub const SHEET_HANDED_OVER: Action = Action::new("eos.settlement.sheet_hand_over");

/// Warning: days up to the last working day were not reviewed. Blocks sending while the company asks for it.
pub const ATTENDANCE_SHEET_MISSING: &str = "ATTENDANCE_SHEET_MISSING";
/// Warning: the reviewed days are not those of today. Blocks sending while the company asks for it.
pub const ATTENDANCE_SHEET_CHANGED: &str = "ATTENDANCE_SHEET_CHANGED";
/// Warning: the sheet was dismissed, so its days are neither added nor deducted. It stops nothing.
pub const ATTENDANCE_LEFT_OUT: &str = "ATTENDANCE_LEFT_OUT";
/// Warning: overtime of his is in no amount of the settlement: nothing may say that he received everything. It stops nothing.
pub const ATTENDANCE_OVERTIME_UNPAID: &str = "ATTENDANCE_OVERTIME_UNPAID";
/// Warning: nobody but the leaver can confirm his days: hand the request to somebody.
pub const NO_SHEET_REVIEWER: &str = "NO_SHEET_REVIEWER";
/// A refusal: he asked for the sheet, or hands it to himself.
const PREPARED_THE_SHEET: &str = "PREPARED_THE_SHEET";

const MIN_REASON: usize = 3;
const MAX_REASON: usize = 500;

/// Where the attendance sheet of a settlement stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSheetState {
    /// Nobody asked for it.
    #[default]
    NotAsked,
    /// It waits for whoever confirms it.
    Pending,
    Confirmed,
    /// The settlement goes on without these days, neither added nor deducted.
    Dismissed,
}

impl SettlementSheetState {
    pub const ALL: [SettlementSheetState; 4] = [
        SettlementSheetState::NotAsked,
        SettlementSheetState::Pending,
        SettlementSheetState::Confirmed,
        SettlementSheetState::Dismissed,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            SettlementSheetState::NotAsked => "NOT_ASKED",
            SettlementSheetState::Pending => "PENDING",
            SettlementSheetState::Confirmed => "CONFIRMED",
            SettlementSheetState::Dismissed => "DISMISSED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.db_value() == value)
    }
}

/// The states of a comma-separated list. 400 `attendance_sheet` INVALID_VALUE.
pub fn parse_states(text: Option<&str>) -> Result<Vec<SettlementSheetState>, AppError> {
    text.into_iter()
        .flat_map(|text| text.split(','))
        .map(|one| {
            SettlementSheetState::from_db(one.trim())
                .ok_or_else(|| invalid("attendance_sheet", "INVALID_VALUE"))
        })
        .collect()
}

/// What a dismissed attendance sheet leaves out of the settlement: neither added nor deducted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementLeftOut {
    /// Who dismissed it; null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    pub at: Timestamp,
    pub reason: String,
    /// How many days.
    pub days: i64,
    pub absent_days: i64,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    pub overtime_approved_minutes: i64,
    pub overtime_waiting_minutes: i64,
}

/// The attendance sheet on the settlement and in the list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheet {
    /// Of the newest request. One that still waited when the settlement was decided or cancelled counts as NOT_ASKED: nobody has to do
    /// anything. So does a dismissal from before dismissing meant to go on without the days.
    pub state: SettlementSheetState,
    /// It is confirmed or dismissed, and the days are not those of today. In the list only another last working day counts: what changed in
    /// a day is said by the settlement itself and by its attendance sheet.
    pub changed: bool,
    /// What the settlement leaves out because the sheet was dismissed; in every state of the settlement, also once it is paid. Null otherwise.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left_out: Option<SettlementLeftOut>,
    /// Overtime that was recorded for him and is in no amount of this settlement (warning ATTENDANCE_OVERTIME_UNPAID): of a dismissed sheet,
    /// of days nobody reviewed, or of a pay group that enters overtime by hand, less the overtime entered by hand in the run of the month.
    /// Above 0 the receipt must not say that he received everything: say that this settlement does not count it. Of a dismissed sheet: while
    /// the settlement is a draft, ask for the sheet again and have it confirmed. An addition typed by hand is not linked to it and changes
    /// nothing here. Once the settlement is confirmed, no payroll run and no correction of a payslip counts it.
    pub overtime_unpaid_minutes: i64,
}

/// One request and what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheetRequest {
    pub id: Uuid,
    /// Never NOT_ASKED.
    pub state: SettlementSheetState,
    pub asked_at: Timestamp,
    /// Who asked, or whose change made the system ask (`by_system`): he does not decide it, the account owner excepted. Null for a user
    /// without an employee record, as everywhere here, and when nobody did it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub asked_by: Option<EmployeeRef>,
    /// The system asked, because the company wants a sheet for every final settlement.
    pub by_system: bool,
    /// Whom it was handed to, because nobody else could confirm it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub handed_to: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_by: Option<EmployeeRef>,
    /// The last working day it was decided for; null as `day_count`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_day: Option<CivilDate>,
    /// How many days were confirmed or left out; null while it waits, and for a dismissal from before the days were kept.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub day_count: Option<i32>,
    /// Why it was dismissed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
}

/// Of which settlement the sheet is. LEAVE does not occur yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSheetKind {
    Final,
    Leave,
}

/// The sums of the days of a sheet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheetTotals {
    pub days: i64,
    pub planned_minutes: i64,
    pub worked_minutes: i64,
    /// Without those that were excused.
    pub absent_days: i64,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    pub excused_minutes: i64,
    pub overtime_approved_minutes: i64,
    pub overtime_waiting_minutes: i64,
}

/// A request of his that waits. Its content is not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheetWaiting {
    pub kind: LeaverRequestKind,
    /// The correction, short absence, overtime request or leave request.
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// The first day of the sheet it touches.
    pub from: CivilDate,
    /// The last day of the sheet it touches.
    pub to: CivilDate,
}

/// A changed day of a closed month, without its amount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheetDifference {
    pub difference_id: Uuid,
    /// The month whose attendance sheet has the day.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub work_date: CivilDate,
    pub cause: SheetDifferenceCause,
    pub state: SettlementDifferenceState,
}

/// The attendance sheet of one settlement. No amount is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementAttendance {
    pub settlement_id: Uuid,
    pub kind: SettlementSheetKind,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
    /// The pay group that pays him in the month of his last working day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group: Option<ExitCasePlace>,
    /// The first day of the sheet: the day after the last cut-off of his pay group, or an earlier one that nobody reviewed.
    pub from: CivilDate,
    /// The last day of the sheet.
    pub last_working_day: CivilDate,
    pub state: SettlementSheetState,
    /// As [`SettlementSheet`], each day compared.
    pub changed: bool,
    /// Where the month of the last working day takes attendance from. CONFIRMED_SHEET: confirming also accepts the overtime nobody answered,
    /// and the settlement counts it. LIVE: the records count without a confirmation, and confirming accepts no overtime: only overtime
    /// entered by hand in the run of the month counts. NONE: nothing of attendance counts.
    pub attendance_source: SheetAttendanceSource,
    /// The settlement is sent only once its sheet is confirmed or dismissed (`final_needs_sheet`).
    pub required: bool,
    /// Nothing is missing: the days of today are confirmed or were left out, or there is none to review.
    pub satisfied: bool,
    /// What the settlement leaves out because the sheet was dismissed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left_out: Option<SettlementLeftOut>,
    /// The days to review, oldest first: those no confirmed monthly sheet has and no locked run paid, from the month before the one of
    /// the last working day on. Empty when his pay group takes nothing from attendance.
    pub days: Vec<LeaverDay>,
    /// Of `days`.
    pub totals: SettlementSheetTotals,
    /// His requests that wait for a decision and touch `days`, by their first day. Deciding them first changes the days.
    pub waiting_requests: Vec<SettlementSheetWaiting>,
    /// Changed days of closed months that this settlement takes or leaves out (`attendance_lines` of the settlement), the oldest first. They
    /// are no days of this sheet, and its decision does not touch them.
    pub differences: Vec<SettlementSheetDifference>,
    /// The last working day is over. Before that the sheet can be asked for, not confirmed or dismissed.
    pub days_over: bool,
    /// Sent back with the confirmation and with the dismissal: it decides what was shown.
    pub days_key: String,
    /// Every request, the newest first.
    pub requests: Vec<SettlementSheetRequest>,
    /// Who can decide it now, without the caller; empty unless it is PENDING. Users without an employee record are missing.
    pub waits_for: Vec<EmployeeRef>,
    /// It is PENDING and nobody but the leaver and whoever asked for it can decide it.
    pub no_reviewer: bool,
    /// The caller may ask for it, also again after a dismissal.
    pub may_ask: bool,
    /// The caller may confirm or dismiss it, once `days_over`.
    pub may_decide: bool,
    /// The caller may hand it to somebody: nobody else can decide it.
    pub may_hand_over: bool,
}

/// Confirms the days that were shown.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSheetConfirmInput {
    /// `days_key` as it was read: 409 DAYS_CHANGED when a day changed since.
    pub days_key: String,
}

/// Lets the settlement go on without the days that were shown.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSheetDismissInput {
    /// `days_key` as it was read: 409 DAYS_CHANGED when a day changed since.
    pub days_key: String,
    /// 3–500 characters (LENGTH). Whoever reads the settlement reads it.
    pub reason: String,
    /// True: the caller saw that the settlement does not count the overtime of these days. Needed when the sheet has overtime, approved or
    /// waiting (409 OVERTIME_UNPAID); without overtime it says nothing.
    pub leave_overtime_unpaid: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSheetHandOverInput {
    /// Who shall decide it: an active user who may read the attendance of the leaver (CANNOT_READ), not the leaver himself (IS_LEAVER), and
    /// neither the caller nor whoever asked for it (PREPARED_THE_SHEET), the account owner excepted.
    pub employee_id: Uuid,
}

// --- stored ---------------------------------------------------------------------------------------

/// A stored request.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Stored {
    id: Uuid,
    state: String,
    /// None: the system asked, for nobody in particular.
    asked_by_membership_id: Option<Uuid>,
    by_system: bool,
    asked_at: DateTime<Utc>,
    handed_to_membership_id: Option<Uuid>,
    decided_by_membership_id: Option<Uuid>,
    decided_at: Option<DateTime<Utc>>,
    last_day: Option<NaiveDate>,
    /// Day → digest of what was recorded.
    days: Option<sqlx::types::Json<BTreeMap<NaiveDate, String>>>,
    reason: Option<String>,
    first_day: Option<NaiveDate>,
    left_out: Option<sqlx::types::Json<LeftOutSums>>,
}

/// The sums that a dismissal keeps of its days.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct LeftOutSums {
    days: i64,
    absent_days: i64,
    late_minutes: i64,
    early_leave_minutes: i64,
    short_minutes: i64,
    overtime_approved_minutes: i64,
    overtime_waiting_minutes: i64,
    /// Both together, of the days that have some.
    #[serde(default)]
    overtime_by_day: BTreeMap<NaiveDate, i64>,
}

impl LeftOutSums {
    fn of(days: &[LeaverDay]) -> Self {
        let totals = SettlementSheetTotals::of(days);
        let overtime = days.iter().map(|day| {
            let minutes = day.overtime_approved_minutes + day.overtime_waiting_minutes;
            (day.work_date.as_naive(), minutes)
        });
        LeftOutSums {
            days: totals.days,
            absent_days: totals.absent_days,
            late_minutes: totals.late_minutes,
            early_leave_minutes: totals.early_leave_minutes,
            short_minutes: totals.short_minutes,
            overtime_approved_minutes: totals.overtime_approved_minutes,
            overtime_waiting_minutes: totals.overtime_waiting_minutes,
            overtime_by_day: overtime.filter(|(_, minutes)| *minutes > 0).collect(),
        }
    }

    fn overtime(&self) -> i64 {
        self.overtime_approved_minutes + self.overtime_waiting_minutes
    }
}

impl SettlementSheetTotals {
    fn of(days: &[LeaverDay]) -> Self {
        let sum = |of: fn(&LeaverDay) -> i64| -> i64 { days.iter().map(of).sum() };
        SettlementSheetTotals {
            days: count(days.len()),
            planned_minutes: sum(|day| day.planned_minutes),
            worked_minutes: sum(|day| day.worked_minutes),
            absent_days: sum(|day| i64::from(day.is_absent() && !day.absence_excused)),
            late_minutes: sum(|day| day.late_minutes),
            early_leave_minutes: sum(|day| day.early_leave_minutes),
            short_minutes: sum(|day| day.short_minutes),
            excused_minutes: sum(|day| day.excused_minutes),
            overtime_approved_minutes: sum(|day| day.overtime_approved_minutes),
            overtime_waiting_minutes: sum(|day| day.overtime_waiting_minutes),
        }
    }
}

fn count(of: usize) -> i64 {
    i64::try_from(of).unwrap_or(i64::MAX)
}

impl Stored {
    /// As it is stored, for the history.
    fn state(&self) -> Result<SettlementSheetState, AppError> {
        SettlementSheetState::from_db(&self.state).ok_or_else(AppError::internal)
    }

    /// What it means for the settlement: a dismissal without days is none (before 0190).
    fn means(&self) -> Result<SettlementSheetState, AppError> {
        Ok(match self.state()? {
            SettlementSheetState::Dismissed if self.last_day.is_none() => {
                SettlementSheetState::NotAsked
            }
            state => state,
        })
    }

    /// The days that were decided.
    fn days(&self) -> impl Iterator<Item = NaiveDate> + '_ {
        self.days.iter().flat_map(|days| days.0.keys().copied())
    }

    /// The days of today are not those that were decided: another last working day, a day recorded otherwise, or one that was not
    /// there. A decided day that a monthly sheet or a locked run has by now changes nothing.
    fn differs(&self, last_day: NaiveDate, days: &[LeaverDay]) -> bool {
        let kept = self.days.as_ref().map(|days| &days.0);
        self.last_day != Some(last_day)
            || days.iter().any(|day| {
                kept.and_then(|kept| kept.get(&day.work_date.as_naive())) != Some(&day.key)
            })
    }
}

/// The requests of a settlement, the newest first.
async fn stored_of(tx: &mut TenantTx, settlement: Uuid) -> Result<Vec<Stored>, AppError> {
    sqlx::query_as(
        "SELECT id, state, asked_by_membership_id, by_system, asked_at, handed_to_membership_id, decided_by_membership_id, decided_at, \
                last_day, days, reason, first_day, left_out \
         FROM eos_settlement_sheets WHERE tenant_id = $1 AND settlement_id = $2 ORDER BY asked_at DESC, id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the attendance sheet of a settlement"))
}

/// The newest request of a settlement, as far as the settlement itself says it.
#[derive(Debug, sqlx::FromRow)]
struct Newest {
    settlement_id: Uuid,
    state: String,
    last_day: Option<NaiveDate>,
    decided_by_membership_id: Option<Uuid>,
    decided_at: Option<DateTime<Utc>>,
    reason: Option<String>,
    left_out: Option<sqlx::types::Json<LeftOutSums>>,
}

impl Newest {
    /// What `s` leaves out: the sheet was dismissed for its last working day, and it had days.
    fn left_out(
        &self,
        s: &Settlement,
        names: &HashMap<Uuid, EmployeeRef>,
    ) -> Option<SettlementLeftOut> {
        let sums = &self.left_out.as_ref()?.0;
        let by = self.decided_by_membership_id?;
        (sums.days > 0 && self.last_day == Some(s.last_working_day.as_naive())).then_some(
            SettlementLeftOut {
                by: names.get(&by).cloned(),
                at: Timestamp::from_datetime(self.decided_at?),
                reason: self.reason.clone()?,
                days: sums.days,
                absent_days: sums.absent_days,
                late_minutes: sums.late_minutes,
                early_leave_minutes: sums.early_leave_minutes,
                short_minutes: sums.short_minutes,
                overtime_approved_minutes: sums.overtime_approved_minutes,
                overtime_waiting_minutes: sums.overtime_waiting_minutes,
            },
        )
    }
}

/// Puts on each of `settlements` its attendance sheet, without comparing the days.
pub(crate) async fn fill(
    tx: &mut TenantTx,
    settlements: &mut [Settlement],
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = settlements.iter().map(|one| one.id).collect();
    let rows: Vec<Newest> = sqlx::query_as(
        "SELECT DISTINCT ON (settlement_id) settlement_id, state, last_day, decided_by_membership_id, decided_at, reason, left_out \
         FROM eos_settlement_sheets \
         WHERE tenant_id = $1 AND settlement_id = ANY($2) ORDER BY settlement_id, asked_at DESC, id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the attendance sheets of settlements"))?;
    let dismissed = rows.iter().filter(|one| one.left_out.is_some());
    let deciders: Vec<Uuid> = dismissed
        .filter_map(|one| one.decided_by_membership_id)
        .collect();
    let names = if deciders.is_empty() {
        HashMap::new()
    } else {
        people::insights::refs_by_employee_or_membership(tx, &deciders).await?
    };
    let mut found: HashMap<Uuid, Newest> = rows
        .into_iter()
        .map(|one| (one.settlement_id, one))
        .collect();
    for settlement in settlements {
        let mut sheet = SettlementSheet::default();
        if let Some(newest) = found.remove(&settlement.id) {
            let stored =
                SettlementSheetState::from_db(&newest.state).ok_or_else(AppError::internal)?;
            sheet.state = shown_state(settlement, stored, newest.last_day);
            sheet.changed = is_decided(sheet.state)
                && newest.last_day != Some(settlement.last_working_day.as_naive());
            sheet.left_out = newest.left_out(settlement, &names);
        }
        sheet.overtime_unpaid_minutes =
            overtime_unpaid(&settlement.salary_kept, sheet.left_out.as_ref());
        settlement.attendance_sheet = sheet;
    }
    Ok(())
}

/// Overtime that is in no amount (pure): the months of the settlement say it, those that leave days out with the overtime of these days. A
/// month that was calculated before the dismissal does not know it yet: until the next calculation, and so until the sending, the overtime of
/// the sheet is added. Never where the days are in no month that is paid here: a run may have counted them from its monthly sheet (q1200-4).
fn overtime_unpaid(months: &[KeptSalaryMonth], left_out: Option<&SettlementLeftOut>) -> i64 {
    let counting = || months.iter().map(|one| &one.month).filter(|one| one.counts);
    let of_months: i64 = counting().map(|one| one.overtime_unpaid_minutes).sum();
    let said = counting().any(|one| {
        matches!(
            one.attendance,
            SettlementSalaryAttendance::LeftOut
                | SettlementSalaryAttendance::NotReviewed
                | SettlementSalaryAttendance::Records
        )
    });
    let does_not_know = counting().any(|one| match one.attendance {
        SettlementSalaryAttendance::SettlementSheet => true,
        // The sheet of the month ends before its days do: the others are days of the settlement.
        SettlementSalaryAttendance::MonthlySheet => one.attendance_to.is_none_or(|to| to < one.to),
        _ => false,
    });
    let of_sheet = left_out
        .filter(|_| does_not_know && !said)
        .map_or(0, |one| {
            one.overtime_approved_minutes + one.overtime_waiting_minutes
        });
    of_months + of_sheet
}

// --- where it stands ------------------------------------------------------------------------------

/// The sheet of a settlement against the days of today.
struct Standing {
    state: SettlementSheetState,
    changed: bool,
    satisfied: bool,
    today: LeaverDays,
}

async fn days_of(
    module: &Eos,
    tx: &mut TenantTx,
    s: &Settlement,
    hold: bool,
) -> Result<LeaverDays, AppError> {
    let now = module.approvals.clock.now();
    let whose = (s.employee_id, s.last_working_day.as_naive());
    for_settlement::unreviewed_days(tx, &LeaveCalendar, whose, now, hold).await
}

fn is_decided(state: SettlementSheetState) -> bool {
    matches!(
        state,
        SettlementSheetState::Confirmed | SettlementSheetState::Dismissed
    )
}

fn standing(
    last_day: NaiveDate,
    newest: Option<&Stored>,
    today: LeaverDays,
) -> Result<Standing, AppError> {
    let state = newest.map_or(Ok(SettlementSheetState::NotAsked), Stored::means)?;
    let decided = newest.filter(|_| is_decided(state));
    let changed = decided.is_some_and(|one| one.differs(last_day, &today.days));
    let nothing = today.over && today.days.is_empty();
    Ok(Standing {
        state,
        changed,
        satisfied: nothing || (decided.is_some() && !changed),
        today,
    })
}

/// What the last salary of a settlement takes from its sheet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ForSalary {
    /// It is confirmed for the days of today: they count (T-0290 S-F1).
    pub reviewed: bool,
    /// The days it was dismissed for: nothing of them counts. Also when one of them changed since: that is said, and while the settlement is
    /// a draft somebody decides again. A monthly sheet that is confirmed with them later changes nothing, as [`Stored::differs`] says
    /// (q1200-4).
    /// Each with its minutes of overtime when it was dismissed.
    pub left_out: Vec<(NaiveDate, i64)>,
}

impl ForSalary {
    pub(crate) fn days_left_out(&self) -> Vec<NaiveDate> {
        self.left_out.iter().map(|(day, _)| *day).collect()
    }
}

pub(crate) async fn for_salary(
    module: &Eos,
    tx: &mut TenantTx,
    s: &Settlement,
) -> Result<ForSalary, AppError> {
    let requests = stored_of(tx, s.id).await?;
    let Some(newest) = requests.first() else {
        return Ok(ForSalary::default());
    };
    let last_day = s.last_working_day.as_naive();
    match newest.means()? {
        SettlementSheetState::Confirmed => {
            let today = days_of(module, tx, s, false).await?;
            Ok(ForSalary {
                reviewed: !standing(last_day, Some(newest), today)?.changed,
                ..ForSalary::default()
            })
        }
        SettlementSheetState::Dismissed if newest.last_day == Some(last_day) => Ok(ForSalary {
            reviewed: false,
            left_out: {
                let sums = newest.left_out.as_ref();
                let overtime =
                    |day| sums.and_then(|sums| sums.0.overtime_by_day.get(&day).copied());
                newest
                    .days()
                    .map(|day| (day, overtime(day).unwrap_or(0)))
                    .collect()
            },
        }),
        _ => Ok(ForSalary::default()),
    }
}

/// The `left_out` days in each of the `months` that the settlement pays (pure).
pub(crate) fn left_out_in(months: &[KeptSalaryMonth], left_out: &[NaiveDate]) -> Vec<MonthAndDay> {
    let counting = months.iter().filter(|one| one.month.counts);
    counting
        .filter_map(|one| one.month.from.as_naive().with_day(1))
        .flat_map(|month| left_out.iter().map(move |day| (month, *day)))
        .collect()
}

/// The days whose attendance `s` leaves out, in the months it pays.
pub(crate) async fn left_out_of(
    tx: &mut TenantTx,
    s: &Settlement,
) -> Result<Vec<MonthAndDay>, AppError> {
    let requests = stored_of(tx, s.id).await?;
    let last_day = Some(s.last_working_day.as_naive());
    let Some(newest) = requests.first().filter(|one| one.last_day == last_day) else {
        return Ok(Vec::new());
    };
    if newest.means()? != SettlementSheetState::Dismissed {
        return Ok(Vec::new());
    }
    let days: Vec<NaiveDate> = newest.days().collect();
    Ok(left_out_in(&s.salary_kept, &days))
}

/// [`left_out_of`] for all settlements of `employees` that are not cancelled: (employee, first of the month, day).
pub(crate) async fn days_left_out(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashSet<(Uuid, NaiveDate, NaiveDate)>, AppError> {
    let found: Vec<(Uuid, NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT s.employee_id, to_date(m ->> 'month', 'YYYY-MM'), d.day::date \
         FROM eos_settlements s \
         CROSS JOIN LATERAL (SELECT a.state, a.last_day, a.days FROM eos_settlement_sheets a \
           WHERE a.tenant_id = s.tenant_id AND a.settlement_id = s.id ORDER BY a.asked_at DESC, a.id DESC LIMIT 1) AS n \
         CROSS JOIN LATERAL jsonb_object_keys(n.days) AS d(day) \
         CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.calculation -> 'salary', '[]')) AS m \
         WHERE s.tenant_id = $1 AND s.employee_id = ANY($2) AND s.status <> 'CANCELLED' \
           AND n.state = 'DISMISSED' AND n.last_day = s.last_working_day AND (m ->> 'counts')::boolean",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which days settlements leave out"))?;
    Ok(found.into_iter().collect())
}

/// Can its attendance sheet still be decided?
fn is_open(s: &Settlement) -> bool {
    matches!(
        s.status,
        SettlementStatus::Draft | SettlementStatus::PendingApproval
    )
}

/// A request that nobody can decide any more waits for nobody (q0170-1), and a dismissal without days left nothing out. `sheet_state!` says
/// the same in SQL.
fn shown_state(
    s: &Settlement,
    stored: SettlementSheetState,
    last_day: Option<NaiveDate>,
) -> SettlementSheetState {
    match stored {
        SettlementSheetState::Pending if !is_open(s) => SettlementSheetState::NotAsked,
        SettlementSheetState::Dismissed if last_day.is_none() => SettlementSheetState::NotAsked,
        stored => stored,
    }
}

/// The state that is shown of the sheet `a` of settlement `s`.
macro_rules! sheet_state {
    () => {
        "CASE WHEN (a.state = 'PENDING' AND s.status NOT IN ('DRAFT', 'PENDING_APPROVAL')) \
                OR (a.state = 'DISMISSED' AND a.last_day IS NULL) THEN 'NOT_ASKED' ELSE a.state END"
    };
}
pub(crate) use sheet_state;

/// Says on a settlement that is read what is missing of its attendance sheet: [`ATTENDANCE_SHEET_MISSING`] and [`NO_SHEET_REVIEWER`]
/// until it is approved, [`ATTENDANCE_SHEET_CHANGED`] until it is paid. What is left out and the overtime that is in no amount are said in
/// every state: the receipt needs them.
pub(crate) async fn say(
    module: &Eos,
    tx: &mut TenantTx,
    s: &mut Settlement,
) -> Result<(), AppError> {
    if s.attendance_sheet.left_out.is_some() {
        s.warnings.push(ATTENDANCE_LEFT_OUT.to_owned());
    }
    if s.attendance_sheet.overtime_unpaid_minutes > 0 {
        s.warnings.push(ATTENDANCE_OVERTIME_UNPAID.to_owned());
    }
    let waits = is_open(s);
    let unpaid = s.status == SettlementStatus::Confirmed && s.payment.is_none();
    if !waits && !unpaid {
        return Ok(());
    }
    let requests = stored_of(tx, s.id).await?;
    if !waits && requests.is_empty() {
        return Ok(());
    }
    let today = days_of(module, tx, s, false).await?;
    let standing = standing(s.last_working_day.as_naive(), requests.first(), today)?;
    s.attendance_sheet.changed = standing.changed;
    if standing.satisfied {
        return Ok(());
    }
    if standing.changed {
        s.warnings.push(ATTENDANCE_SHEET_CHANGED.to_owned());
    } else if waits {
        s.warnings.push(ATTENDANCE_SHEET_MISSING.to_owned());
    }
    if let Some(open) = open_request(&requests)?.filter(|_| waits)
        && deciders_of(tx, s, open).await?.free.is_empty()
    {
        s.warnings.push(NO_SHEET_REVIEWER.to_owned());
    }
    Ok(())
}

/// 409 `attendance_sheet` [`ATTENDANCE_SHEET_MISSING`] / [`ATTENDANCE_SHEET_CHANGED`] when the company sends settlements only with a
/// decided sheet and this one has none for the days of today. Asked while the settlement is locked.
pub(crate) async fn refuse_without(
    module: &Eos,
    tx: &mut TenantTx,
    s: &Settlement,
) -> Result<(), AppError> {
    if !needs_sheet(tx).await? {
        return Ok(());
    }
    let requests = stored_of(tx, s.id).await?;
    let today = days_of(module, tx, s, false).await?;
    let standing = standing(s.last_working_day.as_naive(), requests.first(), today)?;
    if standing.satisfied {
        return Ok(());
    }
    Err(if standing.changed {
        conflict(
            "His attendance changed since the attendance sheet of this settlement was decided: ask for it again.",
            "attendance_sheet",
            ATTENDANCE_SHEET_CHANGED,
        )
    } else {
        conflict(
            "The company sends a settlement only once its attendance sheet is confirmed or dismissed: ask for it, or have it decided, first.",
            "attendance_sheet",
            ATTENDANCE_SHEET_MISSING,
        )
    })
}

/// The newest request while it waits.
fn open_request(requests: &[Stored]) -> Result<Option<&Stored>, AppError> {
    let Some(newest) = requests.first() else {
        return Ok(None);
    };
    Ok((newest.state()? == SettlementSheetState::Pending).then_some(newest))
}

/// A request that waits, and for whom.
pub(crate) struct Waits {
    pub employee: Uuid,
    pub last_day: NaiveDate,
    pub asked_by: Option<Uuid>,
    pub handed_to: Option<Uuid>,
}

/// Who decides a request.
#[derive(Debug, Clone, Default)]
pub(crate) struct Deciders {
    /// Whose right reaches it: whoever may confirm his attendance, the reviewer his pay group names, and the one it was handed to while he
    /// may read it. The leaver and whoever asked are among them.
    pub reach: HashSet<Uuid>,
    /// Without the leaver, and without whoever asked unless he is the account owner (q1113-6).
    pub free: HashSet<Uuid>,
    /// The membership of the leaver.
    pub leaver: Option<Uuid>,
}

/// The pay group of each person in the month of his last working day.
pub(crate) async fn groups_of(
    tx: &mut TenantTx,
    people: &[(Uuid, NaiveDate)],
) -> Result<HashMap<(Uuid, NaiveDate), PayGroup>, AppError> {
    let ids: Vec<Uuid> = people.iter().map(|(person, _)| *person).collect();
    let places = people::insights::places_of(tx, &ids).await?;
    let asked: Vec<(Uuid, Uuid, NaiveDate)> = people
        .iter()
        .filter_map(|(person, day)| {
            Some((*person, places.get(person)?.legal_entities.on(*day), *day))
        })
        .collect();
    for_settlement::pay_groups_on(tx, &asked).await
}

pub(crate) fn place_of(group: &PayGroup) -> ExitCasePlace {
    ExitCasePlace {
        id: group.id,
        name_ar: group.name_ar.clone(),
        name_en: group.name_en.clone(),
    }
}

/// The deciders of each of `waiting`, in their order.
pub(crate) async fn deciders(
    tx: &mut TenantTx,
    waiting: &[Waits],
) -> Result<Vec<Deciders>, AppError> {
    let employees: Vec<Uuid> = waiting.iter().map(|one| one.employee).collect();
    let confirm = for_settlement::holders_over_each(tx, &employees, true).await?;
    let handed: Vec<Uuid> = waiting
        .iter()
        .filter(|one| one.handed_to.is_some())
        .map(|one| one.employee)
        .collect();
    let read = for_settlement::holders_over_each(tx, &handed, false).await?;
    let members = people::directory::memberships_of(tx, &employees).await?;
    let people: Vec<(Uuid, NaiveDate)> = waiting
        .iter()
        .map(|one| (one.employee, one.last_day))
        .collect();
    let groups = groups_of(tx, &people).await?;
    let distinct: HashSet<Uuid> = groups.values().map(|group| group.id).collect();
    let mut named: HashMap<Uuid, Uuid> = HashMap::new();
    for group in distinct {
        if let Some(reviewer) = for_settlement::active_reviewer_of(tx, group).await? {
            named.insert(group, reviewer);
        }
    }
    let asked: HashSet<Uuid> = waiting.iter().filter_map(|one| one.asked_by).collect();
    let mut owners: HashSet<Uuid> = HashSet::new();
    for member in asked {
        if is_account_owner(tx, member).await? {
            owners.insert(member);
        }
    }
    let mut found = Vec::with_capacity(waiting.len());
    for one in waiting {
        let mut reach = confirm.get(&one.employee).cloned().unwrap_or_default();
        let may_read = |member: &Uuid| {
            read.get(&one.employee)
                .is_some_and(|all| all.contains(member))
        };
        reach.extend(one.handed_to.filter(may_read));
        let group = groups.get(&(one.employee, one.last_day));
        reach.extend(group.and_then(|group| named.get(&group.id).copied()));
        let leaver = members.get(&one.employee).copied();
        let mut free = reach.clone();
        if let Some(leaver) = leaver {
            free.remove(&leaver);
        }
        if let Some(asked) = one.asked_by.filter(|asked| !owners.contains(asked)) {
            free.remove(&asked);
        }
        found.push(Deciders {
            reach,
            free,
            leaver,
        });
    }
    Ok(found)
}

async fn deciders_of(
    tx: &mut TenantTx,
    s: &Settlement,
    open: &Stored,
) -> Result<Deciders, AppError> {
    let one = Waits {
        employee: s.employee_id,
        last_day: s.last_working_day.as_naive(),
        asked_by: open.asked_by_membership_id,
        handed_to: open.handed_to_membership_id,
    };
    let found = deciders(tx, std::slice::from_ref(&one)).await?;
    found.into_iter().next().ok_or_else(AppError::internal)
}

async fn member_of(tx: &mut TenantTx, employee: Uuid) -> Result<Option<Uuid>, AppError> {
    let members = people::directory::memberships_of(tx, &[employee]).await?;
    Ok(members.get(&employee).copied())
}

/// Does the caller's right reach the sheet of this leaver: he may confirm his attendance, his pay group names him as its reviewer, or
/// `newest` was handed to him? Says nothing about his own ([`refuse_own`]).
async fn in_reach(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    s: &Settlement,
    newest: Option<&Stored>,
) -> Result<bool, AppError> {
    let me = caller.principal.membership_id;
    let employee = s.employee_id;
    if for_settlement::may_confirm_days_of(tx, caller, employee).await? {
        return Ok(true);
    }
    if newest.and_then(|one| one.handed_to_membership_id) == Some(me)
        && for_settlement::may_read_days_of(tx, caller, employee).await?
    {
        return Ok(true);
    }
    let groups = groups_of(tx, &[(employee, s.last_working_day.as_naive())]).await?;
    for group in groups.values() {
        if for_settlement::active_reviewer_of(tx, group.id).await? == Some(me) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// It is his own, and he is not the account owner.
async fn is_own(tx: &mut TenantTx, caller: &Caller<'_>, employee: Uuid) -> Result<bool, AppError> {
    let member = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(tx, member).await?;
    Ok(own == Some(employee) && !is_account_owner(tx, member).await?)
}

/// He asked for it himself, or his change made the system ask, and he is not the account owner: nobody decides what he prepared (q1113-6).
async fn prepared(tx: &mut TenantTx, caller: &Caller<'_>, open: &Stored) -> Result<bool, AppError> {
    let member = caller.principal.membership_id;
    Ok(open.asked_by_membership_id == Some(member) && !is_account_owner(tx, member).await?)
}

async fn manages(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<bool, AppError> {
    match caller.require(tx, SETTLEMENT_MANAGE).await {
        Ok(()) => Ok(true),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

/// One text of all the days: equal keys decide the same days. It also holds what is shown beside what was recorded, the excused
/// minutes, the overtime that is accepted or not, and what waits for an answer (q1113-4); the stored digest of a day does not, so an answer there takes back no review.
async fn key_of(
    tx: &mut TenantTx,
    last_day: NaiveDate,
    days: &[LeaverDay],
) -> Result<String, AppError> {
    let mut text = last_day.to_string();
    for day in days {
        let items = serde_json::to_string(&day.items).map_err(|_| AppError::internal())?;
        text.push_str(&format!(
            "|{}:{}:{}:{}:{items}",
            day.key,
            day.excused_minutes,
            day.overtime_approved_minutes,
            day.overtime_waiting_minutes
        ));
    }
    sqlx::query_scalar("SELECT encode(sha256(convert_to($1, 'UTF8')), 'hex')")
        .bind(text)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("digest the days of a settlement"))
}

/// His requests that wait, each with the days of the sheet it touches (pure).
fn waiting_requests(days: &[LeaverDay]) -> Vec<SettlementSheetWaiting> {
    let mut found: BTreeMap<(LeaverRequestKind, Uuid), SettlementSheetWaiting> = BTreeMap::new();
    for day in days {
        for one in &day.waiting {
            found
                .entry((one.kind, one.id))
                .and_modify(|seen| {
                    seen.from = seen.from.min(day.work_date);
                    seen.to = seen.to.max(day.work_date);
                })
                .or_insert(SettlementSheetWaiting {
                    kind: one.kind,
                    id: one.id,
                    approval_request_id: one.approval_request_id,
                    from: day.work_date,
                    to: day.work_date,
                });
        }
    }
    let mut found: Vec<SettlementSheetWaiting> = found.into_values().collect();
    found.sort_by_key(|one| (one.from, one.kind, one.id));
    found
}

/// The changed days of closed months that the settlement has, without an amount.
fn differences_of(s: &Settlement) -> Vec<SettlementSheetDifference> {
    let mut found: Vec<SettlementSheetDifference> = s
        .attendance_lines
        .iter()
        .map(|line| SettlementSheetDifference {
            difference_id: line.difference_id,
            month: line.month.clone(),
            work_date: line.work_date,
            cause: line.cause,
            state: line.state,
        })
        .collect();
    found.sort_by_key(|one| (one.work_date, one.difference_id));
    found
}

/// The first day of the sheet of `s` as it is today: see [`SettlementAttendance::from`].
async fn first_day(
    tx: &mut TenantTx,
    s: &Settlement,
    group: Option<&PayGroup>,
    days: &[LeaverDay],
) -> Result<NaiveDate, AppError> {
    let last_day = s.last_working_day.as_naive();
    let counted = counted_from(tx, (s.employee_id, last_day), group.map(|group| group.id)).await?;
    let reviewed = days.first().map_or(counted, |day| day.work_date.as_naive());
    Ok(counted.min(reviewed))
}

/// The day after the last cut-off of `group`, never before he was hired; the first of the month without a pay group.
pub(crate) async fn counted_from(
    tx: &mut TenantTx,
    (employee, last_day): (Uuid, NaiveDate),
    group: Option<Uuid>,
) -> Result<NaiveDate, AppError> {
    let facts = people::directory::employee_facts(tx, employee)
        .await?
        .ok_or_else(AppError::internal)?;
    match group {
        Some(group) => for_settlement::counted_from(tx, group, last_day, facts.hire_date).await,
        None => {
            let month = last_day.with_day(1).ok_or_else(AppError::internal)?;
            Ok(month.max(facts.hire_date).min(last_day))
        }
    }
}

/// Everything as it is now. The caller is allowed to read it.
async fn answer(
    module: &Eos,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    s: &Settlement,
) -> Result<SettlementAttendance, AppError> {
    let requests = stored_of(tx, s.id).await?;
    let open = open_request(&requests)?.filter(|_| is_open(s));
    let today = days_of(module, tx, s, false).await?;
    let last_day = s.last_working_day.as_naive();
    let standing = standing(last_day, requests.first(), today)?;
    let waiting = match open {
        Some(open) => Some(deciders_of(tx, s, open).await?.free),
        None => None,
    };
    let groups = groups_of(tx, &[(s.employee_id, last_day)]).await?;
    let group = groups.get(&(s.employee_id, last_day));
    let kept = requests
        .first()
        .filter(|one| one.last_day == Some(last_day) && !standing.changed);
    let from = match kept.and_then(|one| one.first_day) {
        Some(day) => day,
        None => first_day(tx, s, group, &standing.today.days).await?,
    };
    let no_reviewer = waiting.as_ref().is_some_and(HashSet::is_empty);
    let own = is_own(tx, caller, s.employee_id).await?;
    let manages = !own && manages(tx, caller).await?;
    let may_decide = match open {
        Some(one) if !own => {
            in_reach(tx, caller, s, open).await? && !prepared(tx, caller, one).await?
        }
        _ => false,
    };
    let me = caller.principal.membership_id;
    let others: Vec<Uuid> = waiting
        .into_iter()
        .flatten()
        .filter(|one| *one != me)
        .collect();
    let mut who = others.clone();
    who.push(s.employee_id);
    for one in &requests {
        who.extend(one.asked_by_membership_id);
        who.extend(one.handed_to_membership_id);
        who.extend(one.decided_by_membership_id);
    }
    let names = people::insights::refs_by_employee_or_membership(tx, &who).await?;
    let name = |id: Option<Uuid>| id.and_then(|id| names.get(&id).cloned());
    let mut waits_for: Vec<EmployeeRef> =
        others.iter().filter_map(|one| name(Some(*one))).collect();
    waits_for.sort_by(|a, b| a.employee_code.cmp(&b.employee_code));
    Ok(SettlementAttendance {
        settlement_id: s.id,
        kind: SettlementSheetKind::Final,
        employee: name(Some(s.employee_id)),
        pay_group: group.map(place_of),
        from: CivilDate::from_naive(from),
        last_working_day: s.last_working_day,
        // [`standing`] knows the days of a dismissal already.
        state: if standing.state == SettlementSheetState::Pending && !is_open(s) {
            SettlementSheetState::NotAsked
        } else {
            standing.state
        },
        changed: standing.changed,
        attendance_source: for_settlement::attendance_source(
            tx,
            group.map(|group| group.id),
            last_day,
        )
        .await?,
        required: needs_sheet(tx).await?,
        satisfied: standing.satisfied,
        left_out: s.attendance_sheet.left_out.clone(),
        totals: SettlementSheetTotals::of(&standing.today.days),
        waiting_requests: waiting_requests(&standing.today.days),
        differences: differences_of(s),
        days_over: standing.today.over,
        days_key: key_of(tx, last_day, &standing.today.days).await?,
        may_ask: manages
            && s.status == SettlementStatus::Draft
            && open.is_none()
            && can_be_asked(&standing, requests.first()),
        may_decide,
        may_hand_over: manages && no_reviewer,
        waits_for,
        no_reviewer,
        requests: requests
            .iter()
            .map(|one| {
                Ok(SettlementSheetRequest {
                    id: one.id,
                    state: one.state()?,
                    asked_at: Timestamp::from_datetime(one.asked_at),
                    asked_by: name(one.asked_by_membership_id),
                    by_system: one.by_system,
                    handed_to: name(one.handed_to_membership_id),
                    decided_at: one.decided_at.map(Timestamp::from_datetime),
                    decided_by: name(one.decided_by_membership_id),
                    last_day: one.last_day.map(CivilDate::from_naive),
                    day_count: one
                        .days
                        .as_ref()
                        .and_then(|days| i32::try_from(days.0.len()).ok()),
                    reason: one.reason.clone(),
                })
            })
            .collect::<Result<_, AppError>>()?,
        days: standing.today.days,
    })
}

/// Is there anything to decide: days nobody decided, or a dismissal to take back? Also one whose days a confirmed monthly sheet has by now:
/// it is the only way to have them counted (q1200-4).
fn can_be_asked(standing: &Standing, newest: Option<&Stored>) -> bool {
    let leaves_out = || newest.is_some_and(|one| one.days().next().is_some());
    !standing.satisfied || (standing.state == SettlementSheetState::Dismissed && leaves_out())
}

// --- the operations -------------------------------------------------------------------------------

/// Needs `eos.settlement.read`, or the right to decide the sheet once it was asked for. 404 unknown; 403 otherwise, also for an
/// unknown one.
pub async fn get(
    module: &Eos,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<SettlementAttendance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let found = readable(&mut tx, caller, id).await?;
    let shown = answer(module, &mut tx, caller, &found).await?;
    tx.commit().await?;
    Ok(shown)
}

/// The settlement for somebody who reads settlements or may decide its sheet. Who may do neither learns nothing, not even that it
/// exists.
async fn readable(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Settlement, AppError> {
    let found = settlements::load(tx, id).await?;
    if let Some(s) = &found {
        let requests = stored_of(tx, id).await?;
        // Who leaves is no news for everybody who confirms attendance: only once the sheet was asked for. Nor does that right open his
        // own one (q1113-5).
        if !requests.is_empty()
            && in_reach(tx, caller, s, requests.first()).await?
            && !is_own(tx, caller, s.employee_id).await?
        {
            return Ok(s.clone());
        }
    }
    caller.require(tx, SETTLEMENT_READ).await?;
    found.ok_or_else(AppError::not_found)
}

/// Needs `eos.settlement.manage`. Asks for the sheet of a draft; whoever can decide it is told. After a dismissal it takes that back. 404
/// unknown; 400 `settlement_id` OWN_SETTLEMENT; 409 `status` NOT_DRAFT, `state` SHEET_PENDING (it waits already), NOTHING_TO_REVIEW (no day
/// is left, or the days of today are confirmed). Audited.
pub async fn ask(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<SettlementAttendance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let mut draft = draft_for(&mut tx, caller, id).await?;
    let before = stored_of(&mut tx, id).await?;
    if open_request(&before)?.is_some() {
        return Err(conflict(
            "The attendance sheet was asked for and waits for its decision.",
            "state",
            "SHEET_PENDING",
        ));
    }
    let today = days_of(module, &mut tx, &draft, false).await?;
    let last_day = draft.last_working_day.as_naive();
    if !can_be_asked(&standing(last_day, before.first(), today)?, before.first()) {
        return Err(conflict(
            "No day of his attendance waits for a review.",
            "state",
            "NOTHING_TO_REVIEW",
        ));
    }
    let me = caller.principal.membership_id;
    let actor = Actor::from_principal(&caller.principal);
    open_new(&mut tx, (&actor, meta), &draft, (Some(me), false)).await?;
    // What a dismissal left out is open again.
    fill(&mut tx, std::slice::from_mut(&mut draft)).await?;
    let shown = answer(module, &mut tx, caller, &draft).await?;
    tx.commit().await?;
    Ok(shown)
}

/// Stores a request for the sheet of `s`, tells whoever can decide it, and writes it to the audit log.
async fn open_new(
    tx: &mut TenantTx,
    (actor, meta): (&Actor, &RequestMeta),
    s: &Settlement,
    (asked_by, by_system): (Option<Uuid>, bool),
) -> Result<(), AppError> {
    let request: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlement_sheets (tenant_id, settlement_id, asked_by_membership_id, by_system) VALUES ($1, $2, $3, $4) \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(s.id)
    .bind(asked_by)
    .bind(by_system)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("ask for the attendance sheet of a settlement"))?;
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action: SHEET_ASKED,
            entity_type: "eos_settlement",
            entity_id: Some(s.id),
            before: None,
            after: Some(json!({
                "request_id": request, "last_day": s.last_working_day, "by_system": by_system,
            })),
        },
    )
    .await?;
    let asked = stored_of(tx, s.id).await?;
    if let Some(open) = open_request(&asked)? {
        let mut people = deciders_of(tx, s, open).await?.free;
        // Who asked himself knows it. Whose change made the system ask does not.
        if let Some(me) = asked_by.filter(|_| !by_system) {
            people.remove(&me);
        }
        tell(tx, s.id, request, &people).await?;
    }
    Ok(())
}

/// Asks for the sheet of the draft `s` while the company wants one for every final settlement and no decision fits the days of today. Done
/// again it does nothing. `by`: whose change it is; he does not decide the sheet. `s` shows the new state. Returns whether it asked.
pub(crate) async fn ask_by_system(
    module: &Eos,
    tx: &mut TenantTx,
    s: &mut Settlement,
    by: Option<Uuid>,
) -> Result<bool, AppError> {
    if s.status != SettlementStatus::Draft || !needs_sheet(tx).await? {
        return Ok(false);
    }
    let before = stored_of(tx, s.id).await?;
    if open_request(&before)?.is_some() {
        return Ok(false);
    }
    let today = days_of(module, tx, s, false).await?;
    if standing(s.last_working_day.as_naive(), before.first(), today)?.satisfied {
        return Ok(false);
    }
    let by_system = (&Actor::System, &RequestMeta::default());
    open_new(tx, by_system, s, (by, true)).await?;
    fill(tx, std::slice::from_mut(s)).await?;
    Ok(true)
}

/// Tells `people` once that the request waits for them.
async fn tell(
    tx: &mut TenantTx,
    settlement: Uuid,
    request: Uuid,
    people: &HashSet<Uuid>,
) -> Result<(), AppError> {
    let people: Vec<Uuid> = people.iter().copied().collect();
    let notice = alerts::Notice::new(
        alerts::NotificationKind::SettlementSheetWaiting,
        alerts::EntityType::Settlement,
        settlement,
    )
    .once_per(request.to_string());
    alerts::notify(tx, &notice, &people).await.map(|_| ())
}

/// The settlement, locked, and its request that waits, for the one who decides it. The order of the refusals: 403 / 404 as [`get`],
/// 403 without the right to decide, 400 his own, 409 a settlement that is over, 409 no request that waits, 409 he asked for it.
async fn to_decide(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<(Settlement, Stored), AppError> {
    let seen = readable(tx, caller, id).await?;
    let asked = stored_of(tx, id).await?;
    if !in_reach(tx, caller, &seen, asked.first()).await? {
        return Err(AccessDenied.into());
    }
    refuse_own(tx, caller, seen.employee_id, "settlement_id").await?;
    let (current, open) = locked_open(tx, id).await?;
    // It may be another request than the one seen: decided and asked for again while this waited for the lock.
    if !in_reach(tx, caller, &current, Some(&open)).await? {
        return Err(AccessDenied.into());
    }
    if prepared(tx, caller, &open).await? {
        return Err(conflict(
            "This attendance sheet was asked for by you, or because of your change: somebody else decides it.",
            "member",
            PREPARED_THE_SHEET,
        ));
    }
    Ok((current, open))
}

/// The settlement, row-locked, with its request that waits. 404 unknown; 409 `status` NOT_OPEN, `state` NOT_PENDING.
async fn locked_open(tx: &mut TenantTx, id: Uuid) -> Result<(Settlement, Stored), AppError> {
    let current = settlements::lock(tx, id).await?;
    if !is_open(&current) {
        return Err(conflict(
            "This settlement is decided already.",
            "status",
            "NOT_OPEN",
        ));
    }
    let requests = stored_of(tx, id).await?;
    let open = open_request(&requests)?.cloned().ok_or_else(|| {
        conflict(
            "No attendance sheet of this settlement waits for a decision.",
            "state",
            "NOT_PENDING",
        )
    })?;
    Ok((current, open))
}

/// The days of the sheet of `s` as they are decided, held until the transaction ends. 409 `days` NOT_OVER, `days_key` DAYS_CHANGED.
async fn seen_days(
    module: &Eos,
    tx: &mut TenantTx,
    s: &Settlement,
    days_key: &str,
) -> Result<Vec<LeaverDay>, AppError> {
    // No punch is saved between reading the days and the end of this transaction.
    let today = days_of(module, tx, s, true).await?;
    if !today.over {
        return Err(conflict(
            "His last working day is not over yet.",
            "days",
            "NOT_OVER",
        ));
    }
    if key_of(tx, s.last_working_day.as_naive(), &today.days).await? != days_key {
        return Err(conflict(
            "His attendance changed since you read it. Read it again before you decide.",
            "days_key",
            "DAYS_CHANGED",
        ));
    }
    Ok(today.days)
}

/// Stores the decision about the request `open` of `s`: a dismissal when it has a reason and its sums.
async fn store_decision(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    (s, open): (&Settlement, &Stored),
    days: &[LeaverDay],
    dismissal: Option<(&str, LeftOutSums)>,
) -> Result<(), AppError> {
    let last_day = s.last_working_day.as_naive();
    let groups = groups_of(tx, &[(s.employee_id, last_day)]).await?;
    let from = first_day(tx, s, groups.get(&(s.employee_id, last_day)), days).await?;
    let digests: BTreeMap<NaiveDate, &str> = days
        .iter()
        .map(|day| (day.work_date.as_naive(), day.key.as_str()))
        .collect();
    let state = match dismissal {
        Some(_) => SettlementSheetState::Dismissed,
        None => SettlementSheetState::Confirmed,
    };
    let (reason, sums) = dismissal.unzip();
    sqlx::query(
        "UPDATE eos_settlement_sheets SET state = $4, decided_by_membership_id = $3, decided_at = clock_timestamp(), \
                last_day = $5, days = $6, first_day = $7, reason = $8, left_out = $9 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(open.id)
    .bind(caller.principal.membership_id)
    .bind(state.db_value())
    .bind(last_day)
    .bind(sqlx::types::Json(&digests))
    .bind(from)
    .bind(reason)
    .bind(sums.map(sqlx::types::Json))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("decide the attendance sheet of a settlement"))?;
    Ok(())
}

/// Needs the right to decide the sheet: `time.sheet.confirm` covering the leaver, that his pay group names the caller as its reviewer, or
/// that it was handed to him. 400 `settlement_id` OWN_SETTLEMENT (the account owner may); 409 `member` PREPARED_THE_SHEET (he asked for it, or
/// the system did because of his change; the account owner may), `status` NOT_OPEN, `state` NOT_PENDING, `days` NOT_OVER (the last working day
/// is not over), `days_key` DAYS_CHANGED. Audited with the number of days.
pub async fn confirm(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementSheetConfirmInput,
) -> Result<SettlementAttendance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (mut current, open) = to_decide(&mut tx, caller, id).await?;
    let days = seen_days(module, &mut tx, &current, &input.days_key).await?;
    store_decision(&mut tx, caller, (&current, &open), &days, None).await?;
    let facts = json!({
        "request_id": open.id, "last_day": current.last_working_day, "day_count": days.len(),
    });
    let what = (SHEET_CONFIRMED, id);
    record(&mut tx, caller, meta, what, None, Some(facts)).await?;
    fill(&mut tx, std::slice::from_mut(&mut current)).await?;
    let shown = answer(module, &mut tx, caller, &current).await?;
    tx.commit().await?;
    Ok(shown)
}

/// The settlement goes on without these days: nothing they add and nothing they take counts. Rights and refusals as [`confirm`]; 400 `reason`
/// LENGTH; 409 `leave_overtime_unpaid` OVERTIME_UNPAID when the days have overtime and the caller did not say that he saw it. While the
/// settlement is a draft it can be asked for again. Audited with the number of days and the minutes of overtime, without the reason.
pub async fn dismiss(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementSheetDismissInput,
) -> Result<SettlementAttendance, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (mut current, open) = to_decide(&mut tx, caller, id).await?;
    let days = seen_days(module, &mut tx, &current, &input.days_key).await?;
    let sums = LeftOutSums::of(&days);
    let overtime = sums.overtime();
    if overtime > 0 && !input.leave_overtime_unpaid {
        return Err(conflict(
            "These days have overtime, and the settlement would not count it. Say that you saw that, or confirm the sheet.",
            "leave_overtime_unpaid",
            "OVERTIME_UNPAID",
        ));
    }
    let dismissal = Some((reason, sums));
    store_decision(&mut tx, caller, (&current, &open), &days, dismissal).await?;
    let facts = json!({
        "request_id": open.id, "last_day": current.last_working_day, "day_count": days.len(),
        "overtime_minutes": overtime,
    });
    let what = (SHEET_DISMISSED, id);
    record(&mut tx, caller, meta, what, None, Some(facts)).await?;
    fill(&mut tx, std::slice::from_mut(&mut current)).await?;
    let shown = answer(module, &mut tx, caller, &current).await?;
    tx.commit().await?;
    Ok(shown)
}

/// The facts of the approver about a sheet that was left out and about overtime in no amount, each only when it is not 0.
pub(crate) fn facts_of(s: &Settlement) -> Vec<(&'static str, i64)> {
    let sheet = &s.attendance_sheet;
    let mut facts = vec![
        (
            "sheet_days_left_out",
            sheet.left_out.as_ref().map_or(0, |one| one.days),
        ),
        (
            "sheet_overtime_unpaid_minutes",
            sheet.overtime_unpaid_minutes,
        ),
    ];
    facts.retain(|(_, value)| *value != 0);
    facts
}

/// Who dismissed a sheet of settlement `id` and so decided what it leaves out: he does not approve it.
pub(crate) async fn left_out_by(tx: &mut TenantTx, id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT decided_by_membership_id FROM eos_settlement_sheets \
         WHERE tenant_id = $1 AND settlement_id = $2 AND state = 'DISMISSED' AND last_day IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who left the attendance out of a settlement"))
}

fn check_reason(reason: &str) -> Result<&str, AppError> {
    let reason = reason.trim();
    if (MIN_REASON..=MAX_REASON).contains(&reason.chars().count()) {
        Ok(reason)
    } else {
        Err(invalid("reason", "LENGTH"))
    }
}

/// Needs `eos.settlement.manage`. Gives the request that waits to one person, only while nobody but the leaver and whoever asked can confirm it. He may
/// decide this one and gets no other right; he is told. 404 unknown; 400 `settlement_id` OWN_SETTLEMENT, `employee_id` NOT_FOUND,
/// IS_LEAVER, NO_USER, CANNOT_READ, PREPARED_THE_SHEET (the caller, or whoever asked; not the account owner); 409 `status` NOT_OPEN, `state` NOT_PENDING, HAS_REVIEWER. Audited.
pub async fn hand_over(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementSheetHandOverInput,
) -> Result<SettlementAttendance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let (current, open) = locked_open(&mut tx, id).await?;
    let leaver = current.employee_id;
    refuse_own(&mut tx, caller, leaver, "settlement_id").await?;
    if !deciders_of(&mut tx, &current, &open).await?.free.is_empty() {
        return Err(conflict(
            "Somebody can confirm this attendance sheet: it waits for them.",
            "state",
            "HAS_REVIEWER",
        ));
    }
    if input.employee_id == leaver {
        return Err(invalid("employee_id", "IS_LEAVER"));
    }
    if people::directory::employee_facts(&mut tx, input.employee_id)
        .await?
        .is_none()
    {
        return Err(invalid("employee_id", "NOT_FOUND"));
    }
    let member = member_of(&mut tx, input.employee_id)
        .await?
        .ok_or_else(|| invalid("employee_id", "NO_USER"))?;
    if [
        Some(caller.principal.membership_id),
        open.asked_by_membership_id,
    ]
    .contains(&Some(member))
        && !is_account_owner(&mut tx, member).await?
    {
        return Err(invalid("employee_id", PREPARED_THE_SHEET));
    }
    let readers = for_settlement::holders_over(&mut tx, leaver, false).await?;
    if !readers.contains(&member) {
        return Err(invalid("employee_id", "CANNOT_READ"));
    }
    sqlx::query(
        "UPDATE eos_settlement_sheets SET handed_to_membership_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(open.id)
    .bind(member)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("hand over the attendance sheet of a settlement"))?;
    let facts = json!({ "request_id": open.id, "handed_to_membership_id": member });
    let what = (SHEET_HANDED_OVER, id);
    record(&mut tx, caller, meta, what, None, Some(facts)).await?;
    tell(&mut tx, id, open.id, &HashSet::from([member])).await?;
    let shown = answer(module, &mut tx, caller, &current).await?;
    tx.commit().await?;
    Ok(shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 4, day).unwrap()
    }

    fn confirmed(last: u32, days: &[(u32, &str)]) -> Stored {
        Stored {
            id: Uuid::nil(),
            state: "CONFIRMED".to_owned(),
            asked_by_membership_id: None,
            by_system: true,
            asked_at: DateTime::UNIX_EPOCH,
            handed_to_membership_id: None,
            decided_by_membership_id: None,
            decided_at: None,
            last_day: Some(day(last)),
            days: Some(sqlx::types::Json(
                days.iter()
                    .map(|(date, key)| (day(*date), (*key).to_owned()))
                    .collect(),
            )),
            reason: None,
            first_day: None,
            left_out: None,
        }
    }

    fn none(over: bool) -> LeaverDays {
        LeaverDays { days: vec![], over }
    }

    #[test]
    fn nothing_to_review_needs_no_sheet_once_the_last_day_is_over() {
        assert!(standing(day(10), None, none(true)).unwrap().satisfied);
        assert!(!standing(day(10), None, none(false)).unwrap().satisfied);
    }

    #[test]
    fn another_last_day_changes_it_and_a_day_that_went_to_a_monthly_sheet_does_not() {
        let kept = confirmed(10, &[(9, "a"), (10, "b")]);
        let same = standing(day(10), Some(&kept), none(true)).unwrap();
        assert!(!same.changed && same.satisfied);
        let other = standing(day(11), Some(&kept), none(false)).unwrap();
        assert!(other.changed && !other.satisfied);
    }

    #[test]
    fn a_dismissal_with_days_satisfies_and_one_from_before_says_nothing() {
        let mut kept = confirmed(10, &[(10, "b")]);
        kept.state = "DISMISSED".to_owned();
        let stands = standing(day(10), Some(&kept), none(true)).unwrap();
        assert_eq!(stands.state, SettlementSheetState::Dismissed);
        assert!(stands.satisfied && !stands.changed);
        let moved = standing(day(11), Some(&kept), none(false)).unwrap();
        assert!(moved.changed && !moved.satisfied);

        (kept.last_day, kept.days) = (None, None);
        let old = standing(day(10), Some(&kept), none(false)).unwrap();
        assert_eq!(old.state, SettlementSheetState::NotAsked);
        assert!(!old.satisfied && !old.changed);
    }

    #[test]
    fn the_states_of_the_filter_and_the_length_of_a_reason() {
        assert_eq!(parse_states(None).unwrap(), []);
        assert_eq!(
            parse_states(Some("PENDING, NOT_ASKED")).unwrap(),
            [
                SettlementSheetState::Pending,
                SettlementSheetState::NotAsked
            ]
        );
        assert!(parse_states(Some("VOID")).is_err());
        assert!(check_reason(" ab ").is_err());
        assert_eq!(check_reason(" abc ").unwrap(), "abc");
    }
}
