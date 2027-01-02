//! The shapes of the daily issues board and of the "ready for payroll" marks in the API contract
//! (T-0256 S1).

use kernel::{CivilDate, EmployeeRef, PageInfo, Timestamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::SheetDecision;
use super::days::Decidable;
use crate::compute::DayStatus;

/// The kind of an issue on the board. LATE, EARLY_LEAVE and SHORT_HOURS are one row of the month
/// sheet (POLICY): a day with several of them is one issue, of the first kind in this order, and a
/// waiver waives all its minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetBoardKind {
    Absence,
    Late,
    EarlyLeave,
    ShortHours,
    MissingPunch,
}

impl SheetBoardKind {
    pub const ALL: [SheetBoardKind; 5] = [
        SheetBoardKind::Absence,
        SheetBoardKind::Late,
        SheetBoardKind::EarlyLeave,
        SheetBoardKind::ShortHours,
        SheetBoardKind::MissingPunch,
    ];

    /// The row of the month sheet the issue is.
    pub(super) const fn item(self) -> Decidable {
        match self {
            SheetBoardKind::Absence => Decidable::Absence,
            SheetBoardKind::Late | SheetBoardKind::EarlyLeave | SheetBoardKind::ShortHours => {
                Decidable::Policy
            }
            SheetBoardKind::MissingPunch => Decidable::MissingPunch,
        }
    }

    pub(super) fn order(self) -> usize {
        Self::ALL
            .iter()
            .position(|kind| *kind == self)
            .unwrap_or(Self::ALL.len())
    }
}

/// Where an issue stands. OPEN: nobody decided it yet. APPLIED: what it costs counts (an absence HR
/// confirmed, or late / early / short minutes company policy deducts by itself). WAIVED: it costs
/// nothing (an excused absence, waived minutes, a missing punch kept as present).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetBoardState {
    Open,
    Applied,
    Waived,
}

/// What can be done on issues of the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetBoardAction {
    /// Count the absence (month sheet decision CONFIRMED). Absences only.
    Apply,
    /// With a reason: excuse the absence (EXCUSED), waive the minutes (WAIVED), keep the day of a
    /// missing punch as present (KEPT).
    Waive,
    /// End the decision in force: an absence or a missing punch is open again, waived minutes count
    /// again.
    Undo,
}

/// The issues of one kind in the window and in reach, by state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetBoardCount {
    pub kind: SheetBoardKind,
    pub open: i64,
    pub applied: i64,
    pub waived: i64,
}

/// One issue: one day of one person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetBoardIssue {
    pub kind: SheetBoardKind,
    pub state: SheetBoardState,
    pub employee: EmployeeRef,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    pub work_date: CivilDate,
    /// The caller's own day: he cannot decide it (the account owner may).
    pub own_record: bool,
    /// The facts the issue shows; sent back with APPLY and WAIVE.
    pub facts_key: String,
    pub day_status: DayStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out: Option<Timestamp>,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    /// Minutes company policy deducts for this day; 0 once waived.
    pub deducted_minutes: i64,
    /// He is exempt from attendance deductions on this day (T-0284): it keeps its result and nothing is deducted. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub deduction_exempt: bool,
    /// The month sheet decision in force; the same one the month sheet shows.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision: Option<SheetDecision>,
    /// An earlier decision ended because the day changed after it.
    pub day_changed: bool,
    /// What the caller may do on this issue now; empty on a confirmed sheet.
    pub actions: Vec<SheetBoardAction>,
}

/// The board of one legal entity for a day or a range of days of one month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetBoard {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub from: CivilDate,
    pub to: CivilDate,
    /// The sheet is confirmed: nothing can be done on it.
    pub confirmed: bool,
    /// One entry per kind, in the order of the kinds, for the window and the filters other than
    /// `kind` and `state`.
    pub counts: Vec<SheetBoardCount>,
    pub items: Vec<SheetBoardIssue>,
    /// Issues that match every filter, on every page.
    pub total: i64,
    pub page: PageInfo,
}

/// One issue an action names.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetBoardRowInput {
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    pub kind: SheetBoardKind,
    /// The `facts_key` of the issue; required with APPLY and WAIVE.
    #[serde(default)]
    pub facts_key: Option<String>,
}

/// One action on 1-200 issues.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetBoardActionInput {
    pub action: SheetBoardAction,
    /// 3-300 characters: required with WAIVE, allowed with APPLY, not allowed with UNDO.
    #[serde(default)]
    pub reason: Option<String>,
    /// 1-200.
    pub rows: Vec<SheetBoardRowInput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetBoardOutcome {
    Done,
    Refused,
}

/// Why the action was refused on one issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetBoardRefusalCode {
    /// Not on this sheet.
    NotFound,
    OutOfReach,
    OwnRecord,
    /// The day changed since it was read.
    DayChanged,
    AlreadyDecided,
    /// The day has no such issue, or the action does not apply to it.
    NotApplicable,
    /// The same issue twice in one call.
    Duplicate,
    /// UNDO: no decision in force.
    NothingToUndo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetBoardRowResult {
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    pub kind: SheetBoardKind,
    pub outcome: SheetBoardOutcome,
    /// DONE with APPLY or WAIVE: the month sheet decision written; DONE with UNDO: the one ended.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision_id: Option<Uuid>,
    /// REFUSED only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<SheetBoardRefusalCode>,
}

/// The result of each issue, in the order sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetBoardActionResult {
    pub done: i64,
    pub refused: i64,
    pub results: Vec<SheetBoardRowResult>,
}

/// One judged day of the sheet and whether it is ready for payroll.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetReadyDay {
    pub date: CivilDate,
    /// HR marked the day as reviewed.
    pub marked: bool,
    /// Marked and no open row on the day.
    pub ready: bool,
    /// Open rows of the month sheet on this day (every type), in reach.
    pub open_items: i64,
    /// Null when the day is not marked, or when the user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub marked_by: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub marked_at: Option<Timestamp>,
}

/// The judged days of the sheet, oldest first, with what is ready and what still holds open rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetReadyDays {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// Days that are ready.
    pub ready_days: i64,
    /// Days with at least one open row.
    pub open_days: i64,
    pub days: Vec<SheetReadyDay>,
}

/// A day or a range of days of the sheet's month.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetReadyInput {
    pub from: CivilDate,
    pub to: CivilDate,
}

/// What a mark or a clear changed, and the days after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetReadyChange {
    /// Days marked (or cleared) by this call.
    pub changed: i64,
    /// Days left unmarked because they still hold open rows; always empty when clearing.
    pub skipped: Vec<CivilDate>,
    pub readiness: SheetReadyDays,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_their_order_and_sheet_row() {
        for (index, kind) in SheetBoardKind::ALL.into_iter().enumerate() {
            assert_eq!(kind.order(), index);
        }
        assert_eq!(SheetBoardKind::Absence.item(), Decidable::Absence);
        assert_eq!(SheetBoardKind::MissingPunch.item(), Decidable::MissingPunch);
        for kind in [
            SheetBoardKind::Late,
            SheetBoardKind::EarlyLeave,
            SheetBoardKind::ShortHours,
        ] {
            assert_eq!(kind.item(), Decidable::Policy);
        }
        assert_eq!(
            serde_json::to_value(SheetBoardKind::EarlyLeave).unwrap(),
            "EARLY_LEAVE"
        );
        assert_eq!(
            serde_json::to_value(SheetBoardRefusalCode::NothingToUndo).unwrap(),
            "NOTHING_TO_UNDO"
        );
    }
}
