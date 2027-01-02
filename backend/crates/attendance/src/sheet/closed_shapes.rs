//! The shapes of confirming, reopening, the history, the differences and the caller's own month
//! (T-0149 part 2b).

use kernel::{CivilDate, EmployeeRef, PageInfo, Timestamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::shapes::{SheetDecisionCode, SheetItemState, SheetItemType, SheetStatus, SheetTotals};
use crate::compute::DayStatus;

/// The pay run of the sheet's entity and month, in the order a run moves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetPayRunState {
    #[default]
    None,
    Draft,
    Calculated,
    /// With the approver.
    Sent,
    Approved,
    Locked,
}

impl SheetPayRunState {
    /// The numbers of the sheet were sent: it cannot be reopened and takes no difference.
    pub fn closed(self) -> bool {
        self >= SheetPayRunState::Sent
    }
}

/// Differences about people in reach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetDifferenceCounts {
    /// Differences of earlier months of this legal entity that wait for a decision.
    pub earlier: i64,
    /// Days of this sheet that changed after it was confirmed and wait.
    pub since_confirmed: i64,
    /// Differences of earlier months added to this sheet.
    pub added: i64,
}

/// Confirm the sheet as it was read.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetConfirmInput {
    /// The `facts_key` of the sheet.
    pub facts_key: String,
    /// A month without any punch, confirmed with no effect on pay. Needs `reason`.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub without_effect: bool,
    /// Leave the whole sheet out of pay although people punched (T-0288): pay takes nothing from attendance for anybody on it, and a day
    /// corrected later opens no difference. Needs `reason`. Opening the sheet again undoes it.
    /// 403 `left_out` OWN_RECORD (and `without_effect`) for whoever stands on the sheet himself, except the account owner.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub left_out: bool,
    /// 3-300 characters; only with `without_effect` or `left_out`.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Open a confirmed sheet again.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetReopenInput {
    /// 10-300 characters.
    pub reason: String,
}

/// The sheet after it was confirmed or reopened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetChange {
    pub status: SheetStatus,
    /// The last confirmed version.
    pub version_no: i32,
    pub at: Timestamp,
    /// The approval request the confirmation was sent to (setting `time.sheet_review_by_chain`, T-0244 S6): pay
    /// reads the sheet as confirmed only once it is approved. Absent when no chain reviews the sheet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_request_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetEventKind {
    Confirmed,
    Reopened,
    TeamReviewed,
}

impl SheetEventKind {
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "CONFIRMED" => Some(SheetEventKind::Confirmed),
            "REOPENED" => Some(SheetEventKind::Reopened),
            "TEAM_REVIEWED" => Some(SheetEventKind::TeamReviewed),
            _ => None,
        }
    }
}

/// One entry of the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetEvent {
    pub kind: SheetEventKind,
    pub at: Timestamp,
    /// Null when the user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actor: Option<EmployeeRef>,
    /// Null on TEAM_REVIEWED; the same for the next one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub version_no: Option<i32>,
    /// The last day that version judged.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_through: Option<CivilDate>,
    /// Confirmed with no effect on pay.
    pub without_effect: bool,
    /// Left out of pay as a whole although people punched; `without_effect` is true then too (T-0288). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub left_out: bool,
    /// Why it was reopened, or confirmed without effect.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetHistory {
    pub items: Vec<SheetEvent>,
}

/// One day as the sheet counts it, with the decisions applied. Also the stored form of
/// `time_sheet_differences.day_before` / `day_after`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetDayValue {
    pub status: DayStatus,
    /// ON_LEAVE only; `private` when the reader may not see the type (T-0178 R8, T-0247).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub leave_type_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out: Option<Timestamp>,
    pub missing_punch: bool,
    /// PRESENT with a missing punch: somebody settled that he did not work that day (T-0280). It costs the day only where a
    /// missing punch is deducted. Always sent.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub missing_punch_not_worked: bool,
    /// He was exempt from attendance deductions on this day: it keeps its result and nothing is deducted for it (T-0284).
    /// Always sent.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub deduction_exempt: bool,
    /// ABSENT only: the day is paid.
    pub absence_excused: bool,
    /// The late, early-leave and short minutes are not deducted.
    pub minutes_waived: bool,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    pub overtime_accepted_minutes: i64,
    pub overtime_refused_minutes: i64,
    /// Nobody accepted or refused them yet; only on a difference.
    pub overtime_waiting_minutes: i64,
    /// Minutes an approved short absence covers; not in the late, early-leave and short minutes
    /// (T-0207). Always sent.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub excused_minutes: i64,
    /// Overtime minutes an approved request asks for; null = none (T-0207). With `overtime_waiting_minutes` the
    /// smaller of the two is the proposal.
    #[serde(default)]
    pub overtime_requested_minutes: Option<i64>,
}

/// Why a closed day changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetDifferenceCause {
    Punch,
    Correction,
    Leave,
    Holiday,
    /// A day (or a week that ended) after the closing day.
    AfterClose,
    /// A day of a person who was left out of the sheet.
    Exclusion,
    /// His hire date or the end of his service changed.
    Employment,
    /// A short absence was approved, or taken back (T-0207).
    ShortAbsence,
    /// An overtime request was approved, or taken back (T-0207).
    OvertimeRequest,
    /// A day of a person whose run was sent before the sheet was confirmed: nothing of it was in his salary (T-0288).
    PaidBefore,
    /// A business trip was approved, or cancelled (T-0270).
    BusinessTrip,
}

impl SheetDifferenceCause {
    pub const ALL: [SheetDifferenceCause; 11] = [
        SheetDifferenceCause::Punch,
        SheetDifferenceCause::Correction,
        SheetDifferenceCause::Leave,
        SheetDifferenceCause::Holiday,
        SheetDifferenceCause::AfterClose,
        SheetDifferenceCause::Exclusion,
        SheetDifferenceCause::Employment,
        SheetDifferenceCause::ShortAbsence,
        SheetDifferenceCause::OvertimeRequest,
        SheetDifferenceCause::PaidBefore,
        SheetDifferenceCause::BusinessTrip,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            SheetDifferenceCause::Punch => "PUNCH",
            SheetDifferenceCause::Correction => "CORRECTION",
            SheetDifferenceCause::Leave => "LEAVE",
            SheetDifferenceCause::Holiday => "HOLIDAY",
            SheetDifferenceCause::AfterClose => "AFTER_CLOSE",
            SheetDifferenceCause::Exclusion => "EXCLUSION",
            SheetDifferenceCause::Employment => "EMPLOYMENT",
            SheetDifferenceCause::ShortAbsence => "SHORT_ABSENCE",
            SheetDifferenceCause::OvertimeRequest => "OVERTIME_REQUEST",
            SheetDifferenceCause::PaidBefore => "PAID_BEFORE",
            SheetDifferenceCause::BusinessTrip => "BUSINESS_TRIP",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.db_value() == value)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetDifferenceStatus {
    #[default]
    Pending,
    Added,
    Ignored,
    SettledOutside,
    /// The day went back to what was paid, or its sheet was reopened.
    Void,
}

impl SheetDifferenceStatus {
    pub const ALL: [SheetDifferenceStatus; 5] = [
        SheetDifferenceStatus::Pending,
        SheetDifferenceStatus::Added,
        SheetDifferenceStatus::Ignored,
        SheetDifferenceStatus::SettledOutside,
        SheetDifferenceStatus::Void,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            SheetDifferenceStatus::Pending => "PENDING",
            SheetDifferenceStatus::Added => "ADDED",
            SheetDifferenceStatus::Ignored => "IGNORED",
            SheetDifferenceStatus::SettledOutside => "SETTLED_OUTSIDE",
            SheetDifferenceStatus::Void => "VOID",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.db_value() == value)
    }
}

/// A day that changed after its sheet was confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetDifference {
    pub id: Uuid,
    pub legal_entity_id: Uuid,
    /// The pay group whose confirmed sheet has the day; null on the sheet of the legal entity. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_group_id: Option<Uuid>,
    /// The month of the confirmed sheet (`YYYY-MM`).
    pub month: String,
    pub work_date: CivilDate,
    pub employee: EmployeeRef,
    /// The caller's own day: he cannot decide it (the account owner may).
    pub own_record: bool,
    pub cause: SheetDifferenceCause,
    pub status: SheetDifferenceStatus,
    /// What was paid; null when the day was paid with no effect from attendance.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before: Option<SheetDayValue>,
    pub after: SheetDayValue,
    /// More is deducted, or less overtime is paid, than before.
    pub against_employee: bool,
    /// The facts this difference shows; sent back with the decision.
    pub facts_key: String,
    /// PENDING only: the salary month that ADD would use (`YYYY-MM`); null when there is none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub target_month: Option<String>,
    /// PENDING: every salary month that may take it now (`YYYY-MM`), the earliest first (= `target_month`). Send
    /// one as `salary_month` to choose another, for example when the earliest one will never have a pay run.
    /// ADDED (T-0231 slice 2): the other salary months it may go to with `POST …/move`; the month it has is not in it.
    /// Whether a payslip holds it already, the move answers (409 IN_RUN, ALREADY_PAID).
    #[serde(default)]
    pub open_months: Vec<String>,
    /// ADDED only (`YYYY-MM`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub added_to_month: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// Null when it waits, when the system closed it, or when the user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_by: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

/// A page of differences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetDifferencePage {
    pub items: Vec<SheetDifference>,
    /// Differences that match the filter, on every page.
    pub total: i64,
    pub page: PageInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetDifferenceAction {
    Add,
    Ignore,
    SettleOutside,
}

/// The decision on one difference.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetDifferenceInput {
    pub action: SheetDifferenceAction,
    /// Required with ADD when `after.overtime_waiting_minutes` is above 0 (0 to those minutes); not
    /// allowed otherwise.
    #[serde(default)]
    pub accepted_minutes: Option<i64>,
    /// 3-300 characters; required with IGNORE and SETTLE_OUTSIDE, and with ADD when other overtime is accepted
    /// than offered: the waiting minutes, or fewer when an approved request asked for fewer. The employee may
    /// see it.
    #[serde(default)]
    pub reason: Option<String>,
    /// The `facts_key` of the difference.
    pub facts_key: String,
    /// With ADD only: one of `open_months`; `target_month` when it is left out.
    #[serde(default)]
    pub salary_month: Option<String>,
}

/// An ADDED difference goes to another salary, or was settled outside payroll (T-0231 slice 2). Exactly one of
/// `salary_month` and `settled_outside`.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetDifferenceMoveInput {
    /// `YYYY-MM`: one of `open_months` of the difference (never the month it has now). Not with `settled_outside`.
    #[serde(default)]
    pub salary_month: Option<String>,
    /// Paid or taken outside payroll, for example in the final settlement. Needs `reason`.
    #[serde(default)]
    pub settled_outside: bool,
    /// 3-300 characters; required with `settled_outside` and not allowed otherwise. The employee may see it.
    #[serde(default)]
    pub reason: Option<String>,
    /// The `added_to_month` the person saw (`YYYY-MM`). Another one now: 409 `expected_month` STALE_VERSION.
    pub expected_month: String,
}

/// Whether a payslip holds an ADDED difference (T-0231 slice 2), as payroll answers it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DifferenceHolder {
    /// No payslip settles it, and none holds it back in a run that is not locked.
    #[default]
    Free,
    /// A payslip of a run that is not locked settles it or holds it back: delete or calculate that run first.
    InRun,
    /// A payslip of a LOCKED run settles it: it was paid or taken.
    Paid,
    /// His final settlement was sent and settles it, or leaves it out (T-0290).
    InSettlement,
}

/// The caller's own month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyAttendanceMonth {
    /// `YYYY-MM`.
    pub month: String,
    pub from: CivilDate,
    pub to: CivilDate,
    /// The last judged day; null when no day is over.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub computed_to: Option<CivilDate>,
    pub status: SheetStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_at: Option<Timestamp>,
    /// Confirmed with no effect on pay.
    pub without_effect: bool,
    /// He is left out of the sheet; his days do not count yet.
    pub left_out: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left_out_reason: Option<String>,
    pub totals: SheetTotals,
    /// The rows of his days, oldest first.
    pub days: Vec<MyAttendanceMonthItem>,
    /// Differences of this month that were added to a later salary.
    pub differences: Vec<MyAttendanceDifference>,
}

/// One row of one of his days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyAttendanceMonthItem {
    #[serde(rename = "type")]
    pub item_type: SheetItemType,
    pub state: SheetItemState,
    pub work_date: CivilDate,
    pub day_status: DayStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out: Option<Timestamp>,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    /// The employee is exempt from attendance deductions on this day (T-0284). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub deduction_exempt: bool,
    /// Covered by an approved short absence; not in the minutes above (T-0207). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub excused_minutes: i64,
    pub overtime_minutes: i64,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision: Option<SheetDecisionCode>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accepted_minutes: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
}

/// A day of this month that changed after the confirmation and was added to a later salary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyAttendanceDifference {
    pub work_date: CivilDate,
    /// Null when the day was paid with no effect from attendance.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before: Option<SheetDayValue>,
    pub after: SheetDayValue,
    /// `YYYY-MM`.
    pub added_to_month: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_closes_the_sheet_from_sent_on() {
        use SheetPayRunState::{Approved, Calculated, Draft, Locked, None, Sent};
        for open in [None, Draft, Calculated] {
            assert!(!open.closed(), "{open:?}");
        }
        for closed in [Sent, Approved, Locked] {
            assert!(closed.closed(), "{closed:?}");
        }
    }

    #[test]
    fn codes_match_their_wire_text() {
        for cause in SheetDifferenceCause::ALL {
            assert_eq!(serde_json::to_value(cause).unwrap(), cause.db_value());
            assert_eq!(SheetDifferenceCause::from_db(cause.db_value()), Some(cause));
        }
        for status in SheetDifferenceStatus::ALL {
            assert_eq!(serde_json::to_value(status).unwrap(), status.db_value());
            assert_eq!(
                SheetDifferenceStatus::from_db(status.db_value()),
                Some(status)
            );
        }
        for kind in ["CONFIRMED", "REOPENED", "TEAM_REVIEWED"] {
            let event = SheetEventKind::from_db(kind).unwrap();
            assert_eq!(serde_json::to_value(event).unwrap(), kind);
        }
        assert_eq!(SheetEventKind::from_db("OTHER"), None);
    }
}
