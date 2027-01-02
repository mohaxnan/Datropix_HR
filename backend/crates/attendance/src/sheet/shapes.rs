//! The shapes of the sheet operations in the API contract (T-0149).

use kernel::{CivilDate, EmployeeRef, PageInfo, Timestamp};
use serde::{Deserialize, Serialize};
use tenancy::settings::SheetPolicy;
use uuid::Uuid;

use super::closed_shapes::{SheetDifferenceCounts, SheetPayRunState};
use crate::compute::DayStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetStatus {
    Open,
    Confirmed,
}

/// The sheets of a month the caller may work on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TimeSheetList {
    pub items: Vec<TimeSheetListItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TimeSheetListItem {
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    /// Set on the sheet of a pay group; null on the sheet of the legal entity. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_group: Option<SheetPayGroup>,
    /// `YYYY-MM`.
    pub month: String,
    /// The days the sheet judges. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub to: CivilDate,
    pub status: SheetStatus,
    /// People of this sheet in the caller's reach.
    pub employees: i64,
}

/// A pay group that counts other days than the calendar month (T-0288): the people it pays stand on a sheet of their own with these days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetPayGroup {
    pub id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
}

impl SheetPayGroup {
    pub(super) fn of(group: &super::GroupSheet) -> Self {
        SheetPayGroup {
            id: group.group,
            name_ar: group.name_ar.clone(),
            name_en: group.name_en.clone(),
        }
    }
}

/// The attendance sheet of one legal entity or of one of its pay groups for a month, for the people in the caller's reach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TimeSheet {
    pub legal_entity_id: Uuid,
    /// Set on the sheet of a pay group; null on the sheet of the legal entity. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_group: Option<SheetPayGroup>,
    /// `YYYY-MM`.
    pub month: String,
    /// The first day it judges: of a pay group it can be a day of the month before.
    pub from: CivilDate,
    /// The last day of the month; of a pay group the last day it counts.
    pub to: CivilDate,
    /// The last judged day (at most yesterday and `closes_on`); null when no day is over.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub computed_to: Option<CivilDate>,
    /// The last day this sheet judges (setting `time.sheet_close_day`).
    pub closes_on: CivilDate,
    pub status: SheetStatus,
    /// Days that this sheet judges are not over yet.
    pub month_running: bool,
    /// Open again after a confirmation.
    pub reopened: bool,
    /// The last confirmed version; null before the first.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub version_no: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_at: Option<Timestamp>,
    /// Null when it is not confirmed, or when the user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_by: Option<EmployeeRef>,
    pub counts: SheetCounts,
    pub policy: SheetPolicy,
    /// Nobody in reach has a punch or an approved correction in the judged days.
    pub no_punches: bool,
    /// Days on which more than half of the scheduled people have no punch.
    pub suspicious_days: Vec<SheetSuspiciousDay>,
    /// One entry per direct manager of the people in reach.
    pub team_reviews: Vec<SheetTeamReview>,
    /// Confirmed with no effect on pay.
    pub without_effect: bool,
    /// Confirmed and left out of pay as a whole although people punched; `without_effect` is true then too (T-0288). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub left_out: bool,
    /// The numbers of the sheet as one text; sent back to confirm it. Null on a confirmed sheet and
    /// when the caller does not read everybody on the sheet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub facts_key: Option<String>,
    pub pay_run_state: SheetPayRunState,
    pub differences: SheetDifferenceCounts,
    /// The approval request this confirmed sheet still waits for (setting `time.sheet_review_by_chain`, T-0244
    /// S6). While it is there the numbers do not change, but a pay run does not read the sheet as confirmed.
    /// Absent once the chain approved, and on a sheet confirmed without a chain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_request_id: Option<Uuid>,
}

/// Rows and people of the sheet in reach. People left out count only in `employees` and `excluded`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetCounts {
    pub employees: i64,
    /// People with at least one open row.
    pub needs_decision: i64,
    pub clear: i64,
    pub excluded: i64,
    /// Open rows of group DECIDE.
    pub open_items: i64,
    /// Open rows that must be decided before confirming.
    pub must_items: i64,
    /// Open rows whose earlier decision ended because the day changed.
    pub day_changed_items: i64,
    /// Open rows of this type; the same for the next five.
    pub absence: i64,
    pub leave_pending: i64,
    pub missing_punch: i64,
    pub overtime: i64,
    pub correction_pending: i64,
    pub no_pattern: i64,
    /// Every row of group POLICY, waived or not.
    pub policy: i64,
}

/// A day on which the device may have been down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetSuspiciousDay {
    pub date: CivilDate,
    /// People with a work day.
    pub scheduled: i64,
    pub without_punch: i64,
}

/// Whether a manager reviewed his team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetTeamReview {
    pub manager: EmployeeRef,
    /// His direct reports on the sheet.
    pub employee_count: i64,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reviewed_at: Option<Timestamp>,
}

/// The recorded review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetTeamReviewResult {
    /// People on the sheet the caller reaches as a reviewer, without himself.
    pub employee_count: i64,
    pub reviewed_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetEmployeeState {
    NeedsDecision,
    Clear,
    Excluded,
}

/// One person on the sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetEmployee {
    pub employee: EmployeeRef,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    /// Set when his days here begin inside the month: he was hired, or moved from another legal entity.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employed_from: Option<CivilDate>,
    /// Set when his days here end inside the month: he left, or moved to another legal entity.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employed_to: Option<CivilDate>,
    pub state: SheetEmployeeState,
    pub open_items: i64,
    /// The caller himself.
    pub own_record: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub exclusion: Option<SheetExclusion>,
    pub totals: SheetTotals,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetEmployeePage {
    pub items: Vec<SheetEmployee>,
    pub page: PageInfo,
}

/// Why a person is left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetExclusion {
    pub reason: String,
    /// Null when the user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub excluded_by: Option<EmployeeRef>,
    pub excluded_at: Timestamp,
}

/// Leave a person out of the sheet.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetExclusionInput {
    /// 3-300 characters; the employee sees it.
    pub reason: String,
}

/// One person's judged days. A minute is counted once: an absent day has only the absence, a day
/// with a missing punch has no early leave and no short hours.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetTotals {
    pub scheduled_days: i64,
    pub present_days: i64,
    /// Without the excused days.
    pub absent_days: i64,
    /// Absent days decided EXCUSED.
    pub excused_days: i64,
    pub leave_days: i64,
    /// Without the waived days; the same for early leave and short hours.
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    pub waived_minutes: i64,
    /// Covered by approved short absences; in none of the minutes above (T-0207).
    pub excused_minutes: i64,
    pub missing_punch_days: i64,
    /// Days on which he is exempt from attendance deductions (T-0284). Their absences, minutes and missing punches are in the
    /// numbers here and cost nothing. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub deduction_exempt_days: i64,
    /// Accepted by a decision or by the work pattern.
    pub overtime_accepted_minutes: i64,
    pub overtime_refused_minutes: i64,
    pub overtime_waiting_minutes: i64,
}

impl SheetTotals {
    /// Both parts of a month (the person moved to another legal entity in it).
    pub(super) fn add(&mut self, other: &SheetTotals) {
        self.scheduled_days += other.scheduled_days;
        self.present_days += other.present_days;
        self.absent_days += other.absent_days;
        self.excused_days += other.excused_days;
        self.leave_days += other.leave_days;
        self.late_minutes += other.late_minutes;
        self.early_leave_minutes += other.early_leave_minutes;
        self.short_minutes += other.short_minutes;
        self.waived_minutes += other.waived_minutes;
        self.excused_minutes += other.excused_minutes;
        self.missing_punch_days += other.missing_punch_days;
        self.deduction_exempt_days += other.deduction_exempt_days;
        self.overtime_accepted_minutes += other.overtime_accepted_minutes;
        self.overtime_refused_minutes += other.overtime_refused_minutes;
        self.overtime_waiting_minutes += other.overtime_waiting_minutes;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetItemGroup {
    Decide,
    Policy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetItemType {
    Absence,
    /// An absent day that a leave request waiting for approval covers.
    LeavePending,
    MissingPunch,
    Overtime,
    CorrectionPending,
    NoPattern,
    /// Late, early leave or short hours.
    Policy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetItemState {
    Open,
    /// A decision in force.
    Decided,
    /// Settled without a decision: company policy or the work pattern.
    Settled,
}

/// The order of a list of rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetItemSort {
    /// By type, then oldest day first.
    #[default]
    Date,
    /// All rows of one person together.
    Employee,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetDecisionCode {
    Confirmed,
    Excused,
    Kept,
    NotWorked,
    Accepted,
    Refused,
    NotAWorkDay,
    Waived,
}

impl SheetDecisionCode {
    pub const ALL: [SheetDecisionCode; 8] = [
        SheetDecisionCode::Confirmed,
        SheetDecisionCode::Excused,
        SheetDecisionCode::Kept,
        SheetDecisionCode::NotWorked,
        SheetDecisionCode::Accepted,
        SheetDecisionCode::Refused,
        SheetDecisionCode::NotAWorkDay,
        SheetDecisionCode::Waived,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            SheetDecisionCode::Confirmed => "CONFIRMED",
            SheetDecisionCode::Excused => "EXCUSED",
            SheetDecisionCode::Kept => "KEPT",
            SheetDecisionCode::NotWorked => "NOT_WORKED",
            SheetDecisionCode::Accepted => "ACCEPTED",
            SheetDecisionCode::Refused => "REFUSED",
            SheetDecisionCode::NotAWorkDay => "NOT_A_WORK_DAY",
            SheetDecisionCode::Waived => "WAIVED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.db_value() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetOpinionCode {
    DidNotAttend,
    WorkedOrExcused,
    Assigned,
    NotAssigned,
}

impl SheetOpinionCode {
    pub const ALL: [SheetOpinionCode; 4] = [
        SheetOpinionCode::DidNotAttend,
        SheetOpinionCode::WorkedOrExcused,
        SheetOpinionCode::Assigned,
        SheetOpinionCode::NotAssigned,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            SheetOpinionCode::DidNotAttend => "DID_NOT_ATTEND",
            SheetOpinionCode::WorkedOrExcused => "WORKED_OR_EXCUSED",
            SheetOpinionCode::Assigned => "ASSIGNED",
            SheetOpinionCode::NotAssigned => "NOT_ASSIGNED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.db_value() == value)
    }
}

/// One day of one person that needs a look.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetItem {
    #[serde(rename = "type")]
    pub item_type: SheetItemType,
    pub group: SheetItemGroup,
    pub state: SheetItemState,
    /// The sheet cannot be confirmed while the row is open.
    pub must_decide: bool,
    /// The caller's own day: he cannot decide it (the account owner may).
    pub own_record: bool,
    pub employee: EmployeeRef,
    pub work_date: CivilDate,
    /// The facts the row shows; sent back with the decision.
    pub facts_key: String,
    pub day_status: DayStatus,
    /// On an ABSENCE row: a punch outside the allowed time.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub shift_id: Option<Uuid>,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    /// Minutes company policy deducts for this day, before the monthly late allowance.
    pub deducted_minutes: i64,
    /// He is exempt from attendance deductions on this day (T-0284): it keeps its result, nothing is deducted, and its absence
    /// and its missing punch need no decision. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub deduction_exempt: bool,
    /// Late, early-leave and short minutes an approved short absence covers; not in the minutes above
    /// (T-0207). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub excused_minutes: i64,
    /// The short absences of the day that wait for approval or were approved (T-0207). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub short_absences: Vec<SheetShortAbsence>,
    /// The overtime requests of the day that wait for approval, were approved or were refused (T-0207). Always
    /// sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub overtime_requests: Vec<SheetOvertimeRequest>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overtime: Option<SheetOvertime>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub correction: Option<SheetPendingCorrection>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub leave: Option<SheetPendingLeave>,
    /// The manager's answer; null on the caller's own row.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub opinion: Option<SheetOpinion>,
    /// The decision in force.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision: Option<SheetDecision>,
    /// An earlier decision on this row ended because the day changed after it.
    pub day_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetItemPage {
    pub items: Vec<SheetItem>,
    /// Rows that match the filter, on every page.
    pub total: i64,
    pub page: PageInfo,
}

/// The overtime of a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetOvertime {
    pub minutes: i64,
    /// The work pattern accepts them without a decision; they can be refused.
    pub accepted_by_pattern: bool,
    /// Work above the daily cap of the pattern.
    pub over_cap_minutes: i64,
    /// Minutes of this person accepted by decisions in the calendar year of the sheet.
    pub accepted_this_year_minutes: i64,
    /// What an approved request asks for; null = no approved request (T-0207).
    pub requested_minutes: Option<i64>,
    /// The proposal: the smaller of `minutes` and `requested_minutes`, all of them without a request. Accepting
    /// any other number needs a reason (T-0207). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub offered_minutes: i64,
}

/// A correction request that waits for a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetPendingCorrection {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out_at: Option<Timestamp>,
}

/// A short absence on the day of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetShortAbsence {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
    /// PENDING or APPROVED.
    pub status: crate::short_absence::ShortAbsenceStatus,
}

/// An overtime request on the day of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetOvertimeRequest {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// The minutes asked for.
    pub minutes: i64,
    /// PENDING, APPROVED or REJECTED.
    pub status: crate::overtime_request::OvertimeRequestStatus,
}

/// A leave request that waits for approval and covers the day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetPendingLeave {
    pub leave_request_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// `private` when the reader may not see the type (T-0178 R8, T-0247).
    pub leave_type_code: String,
}

/// A decision in force.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetDecision {
    pub id: Uuid,
    pub decision: SheetDecisionCode,
    /// ACCEPTED only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accepted_minutes: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// Null when the user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_by: Option<EmployeeRef>,
    pub decided_at: Timestamp,
}

/// One decision.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetDecisionInput {
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    pub decision: SheetDecisionCode,
    /// Required with ACCEPTED (1 to the computed minutes); not allowed with any other decision.
    #[serde(default)]
    pub accepted_minutes: Option<i64>,
    /// 3-300 characters; required with EXCUSED, REFUSED, NOT_A_WORK_DAY, WAIVED and when other overtime
    /// than the offered minutes is accepted.
    #[serde(default)]
    pub reason: Option<String>,
    /// The `facts_key` of the row.
    pub facts_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetDecisionsInput {
    /// 1-200.
    pub decisions: Vec<SheetDecisionInput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetDecisionOutcome {
    Saved,
    Refused,
}

/// Why a decision was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetRefusalCode {
    /// Not on this sheet.
    NotFound,
    OutOfReach,
    OwnRecord,
    DayChanged,
    AlreadyDecided,
    /// The day has no such row.
    NotApplicable,
    ReasonRequired,
    InvalidReason,
    InvalidMinutes,
    /// The same row twice in one call.
    Duplicate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetDecisionResult {
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    pub decision: SheetDecisionCode,
    pub outcome: SheetDecisionOutcome,
    /// SAVED only; used to undo.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision_id: Option<Uuid>,
    /// REFUSED only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<SheetRefusalCode>,
}

/// The result of each decision, in the order sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetDecisionsResult {
    pub saved: i64,
    pub refused: i64,
    pub results: Vec<SheetDecisionResult>,
}

/// The manager's answer on one day.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SheetOpinionInput {
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    pub opinion: SheetOpinionCode,
    /// 1-300 characters; never shown to the employee.
    #[serde(default)]
    pub note: Option<String>,
}

/// The manager's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetOpinion {
    pub opinion: SheetOpinionCode,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    /// Null when the user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub given_by: Option<EmployeeRef>,
    pub given_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_their_wire_text() {
        for code in SheetDecisionCode::ALL {
            assert_eq!(serde_json::to_value(code).unwrap(), code.db_value());
            assert_eq!(SheetDecisionCode::from_db(code.db_value()), Some(code));
        }
        for code in SheetOpinionCode::ALL {
            assert_eq!(serde_json::to_value(code).unwrap(), code.db_value());
            assert_eq!(SheetOpinionCode::from_db(code.db_value()), Some(code));
        }
    }
}
