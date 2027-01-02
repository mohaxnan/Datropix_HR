//! Recorded violations (card T-0124). HR records a violation of an employee with the investigation
//! notes (Labour Law Art. 71); the table proposes the penalty of the occurrence — the earlier
//! APPROVED penalties of the same type that had been notified and had not expired on the occurrence date count
//! (Art. 68, T-0128; 180 days, or fewer when the company chose so, T-0327), capped at the last step of the rule. A violation discovered more than 30 days ago is
//! refused (Art. 69). The penalty and the money it takes (from the basic salary on the
//! occurrence date, or the base the company chose, [`crate::PenaltyWage`]) are frozen and sent for approval in ONE transaction (approvals type
//! `discipline_penalty`). The decision job applies the decision; an approved money penalty is then
//! deducted by the next payroll run ([`crate::payroll`]).

use access::Caller;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::deadlines;
use crate::objections::ObjectionStatus;
use crate::rules::{Penalty, PenaltyKind, daily_wage, occurrence};
use crate::severities::{self, ViolationSeverity};
use crate::types::{ViolationType, find};
use crate::{
    APPROVAL_TYPE_CODE, Discipline, MonthlyWage, PenaltyWage, VIOLATION_READ, VIOLATION_RECORD,
    ensure_setup, field_error, invalid, query_failed, require_on_employee,
};

pub const VIOLATION_RECORDED: Action = Action::new("discipline.violation.record");
pub(crate) const MAX_NOTES: usize = 4000;
/// Labour Law Art. 69: no charge for a violation discovered more than 30 days ago — recording one
/// is refused (422 `discovered_on: DISCOVERED_OVER_30_DAYS_AGO`, T-0128).
pub(crate) const DISCOVERY_WINDOW_DAYS: i64 = 30;
/// A violation may be recorded at most this many days after it occurred.
const MAX_BACKDATE_DAYS: i64 = 366;
/// Files one violation is recorded with.
pub(crate) const MAX_FILES: usize = 10;

/// The Riyadh day the employee was notified of the penalty of `v`, NULL before.
macro_rules! notified_day {
    () => {
        "(COALESCE(v.notified_at, v.decided_at) AT TIME ZONE 'Asia/Riyadh')::date"
    };
}

/// THE rule of how long a violation `v` counts as an earlier one (T-0327): the last day it does, when it is APPROVED. The
/// repeat count ([`propose_by`]) and the state EXPIRED of the log both read it from here. 180 = [`crate::rules::LOOKBACK_DAYS`],
/// for the violations recorded before the company could choose.
macro_rules! last_day {
    () => {
        concat!(
            "(",
            $crate::violations::notified_day!(),
            " + COALESCE(v.expiry_days, 180)::integer)"
        )
    };
}

/// [`last_day`] of a violation that counts at all: APPROVED, not exempted (`x`), the objection (`o`) not accepted.
macro_rules! expires_on {
    () => {
        concat!(
            "(CASE WHEN v.status = 'APPROVED' AND x.violation_id IS NULL AND o.status IS DISTINCT FROM 'ACCEPTED' THEN ",
            $crate::violations::last_day!(),
            " END)"
        )
    };
}
pub(crate) use {expires_on, last_day, notified_day};

macro_rules! violation_columns {
    () => {
        concat!("v.id, v.employee_id, v.violation_code, v.occurred_on, v.discovered_on, v.prior_count, v.occurrence, \
         v.penalty_kind, v.deduction_bp, v.suspension_days, v.daily_wage, v.deduction_amount, v.investigation_notes, \
         v.warnings, v.status, v.approval_request_id, v.decided_at, v.notified_at, v.deduct_month, v.payroll_run_id, v.deducted_at, \
         v.deducted_total, v.created_at, t.name_ar, t.name_en, v.statement_due_on, r.statement, r.statement_at, \
         r.acknowledged_at, o.id AS objection_id, o.status AS objection_status, o.outcome_amount, v.waived_at, \
         v.waive_reason, v.number, v.severity, v.occurred_time, v.share_with_employee, \
         v.recorded_by_membership_id, t.category, x.exempted_at, \
         o.refunded_total AS objection_refunded, x.taken_amount, x.taken_money, x.refunded_total AS exemption_refunded, \
         p.id AS report_id, v.tell_by_task, v.told_at, v.nobody_to_tell, v.monthly_base, v.base_items, ", $crate::violations::expires_on!(), " AS expires_on")
    };
}

macro_rules! type_join {
    () => {
        " LEFT JOIN discipline_violation_types t ON t.tenant_id = v.tenant_id AND t.code = v.violation_code \
         LEFT JOIN discipline_violation_responses r ON r.tenant_id = v.tenant_id AND r.violation_id = v.id \
         LEFT JOIN discipline_objections o ON o.tenant_id = v.tenant_id AND o.violation_id = v.id \
         LEFT JOIN discipline_exemptions x ON x.tenant_id = v.tenant_id AND x.violation_id = v.id \
         LEFT JOIN discipline_reports p ON p.tenant_id = v.tenant_id AND p.violation_id = v.id"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViolationStatus {
    PendingApproval,
    Approved,
    Rejected,
    Cancelled,
}

impl ViolationStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            ViolationStatus::PendingApproval => "PENDING_APPROVAL",
            ViolationStatus::Approved => "APPROVED",
            ViolationStatus::Rejected => "REJECTED",
            ViolationStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "PENDING_APPROVAL" => Some(ViolationStatus::PendingApproval),
            "APPROVED" => Some(ViolationStatus::Approved),
            "REJECTED" => Some(ViolationStatus::Rejected),
            "CANCELLED" => Some(ViolationStatus::Cancelled),
            _ => None,
        }
    }
}

/// Where the money of the penalty stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeductionStatus {
    /// The penalty takes no money.
    None,
    /// Waiting for the approval decision.
    Pending,
    /// Approved: the next payroll run deducts it.
    Scheduled,
    /// Held by a calculated payroll run (deducted when the run is locked).
    InPayroll,
    Deducted,
    /// Rejected or cancelled: nothing is deducted. Also an approved penalty the company gave up (`waived_at`, T-0244
    /// S5): nothing more is deducted.
    Cancelled,
    /// Approved, but the employee's objection is open: no new payroll run deducts it (T-0142).
    OnHold,
}

/// The penalty the table proposes for a violation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PenaltyProposal {
    pub employee_id: Uuid,
    pub violation_code: String,
    pub occurred_on: CivilDate,
    /// Earlier APPROVED penalties of the same type whose notification date (else decision date)
    /// is not after `occurred_on` and which had not expired on it (Labour Law Art. 68).
    pub prior_count: i32,
    /// 1–10: the step of the rule that applies (its last one for every later occurrence).
    pub occurrence: i32,
    pub penalty: Penalty,
    /// The monthly base / 30 on `occurred_on` (0 without a contract). The base is the basic salary, or for a penalty that takes
    /// money the one the company or the pay group chose (T-0280).
    pub daily_wage: Money,
    /// The money the penalty takes (DEDUCTION / SUSPENSION), else 0.
    pub deduction_amount: Money,
    /// NO_CONTRACT, DISMISSAL_NEEDS_EOS, TABLE_NEEDS_VERIFICATION, PENALTY_BASE_NOT_WORKED_OUT (the chosen base cannot be
    /// worked out for him, so the basic salary counts). (DISCOVERED_OVER_30_DAYS_AGO is
    /// a 422 since T-0128; violations recorded before may still carry it.)
    pub warnings: Vec<String>,
    /// What the money was worked out from; `None` when the penalty takes none or he has no contract. Kept with the violation.
    #[serde(skip)]
    pub(crate) base: Option<PenaltyBase>,
}

/// The wage of a month that the money of a penalty is worked out from (T-0327).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PenaltyBase {
    /// Halalas.
    pub(crate) monthly: i64,
    pub(crate) items: Vec<String>,
}

/// A recorded violation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Violation {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub violation_code: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_name_en: Option<String>,
    pub occurred_on: CivilDate,
    pub discovered_on: CivilDate,
    pub prior_count: i32,
    pub occurrence: i32,
    /// Frozen when recorded.
    pub penalty: Penalty,
    pub daily_wage: Money,
    pub deduction_amount: Money,
    /// Deducted so far by locked payroll runs. Labour Law Art. 70 / 93 caps may spread a penalty
    /// over several months (T-0125).
    pub deducted_amount: Money,
    /// The investigation (the employee's statement and the findings). `null` when the violation
    /// concerns the caller himself (his membership is linked to the violation's employee): no one
    /// reads the notes on his own violations, HR roles included (T-0136). Also when nothing was written (T-0327).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub investigation_notes: Option<String>,
    pub warnings: Vec<String>,
    pub status: ViolationStatus,
    pub deduction_status: DeductionStatus,
    /// `/v1/approvals/requests/{id}`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// When the employee was notified of the approved penalty (set with the approval: the decision
    /// is published to the employee's self-service). Starts the Art. 68 180-day repeat window.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub notified_at: Option<Timestamp>,
    /// `YYYY-MM`: the first payroll month the approved money penalty may be deducted in.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub deduct_month: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payroll_run_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub deducted_at: Option<Timestamp>,
    /// The company gave up what was left of the approved money penalty when a skipped payroll month was closed
    /// (T-0244 S5): nothing more is deducted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waived_at: Option<Timestamp>,
    /// Why it was given up; stays under RLS, never logged. `null` when the violation concerns the caller himself.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waive_reason: Option<String>,
    pub created_at: Timestamp,
    /// The last day of the employee's statement window (company setting
    /// `discipline.statement_window_days`). While it is open and no statement came, the penalty
    /// cannot be approved (409 STATEMENT_WINDOW_OPEN); rejecting stays possible. `null` for
    /// violations recorded before T-0142.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub statement_due_on: Option<CivilDate>,
    /// The employee's written statement (his defence, Labour Law Art. 71); `null` until he submits one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub statement: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub statement_submitted_at: Option<Timestamp>,
    /// When the employee confirmed he read the decision.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub acknowledged_at: Option<Timestamp>,
    /// APPROVED: the last day the employee may object (Labour Law Art. 72: 30 days from `notified_at`,
    /// official holidays not counted). `null` otherwise.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_deadline: Option<CivilDate>,
    /// `/v1/discipline/objections/{id}` when the employee objected.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_status: Option<ObjectionStatus>,
    /// The money the penalty takes after an objection decision: 0 when ACCEPTED, the reduced amount
    /// when AMENDED, else `deduction_amount`.
    pub effective_amount: Money,
    /// PENDING_APPROVAL: the last day the penalty may be imposed (Labour Law Art. 69, R-DP-04: 30 days
    /// after the investigation ends = the later of the statement day and `statement_due_on`). Approving
    /// later is refused (409 DECISION_TOO_LATE); rejecting stays possible. `null` otherwise and for
    /// violations recorded before T-0142.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision_due_on: Option<CivilDate>,
    /// Somebody exempted him: the penalty no longer stands and there is nothing to object to (T-0299).
    pub exempted_at: Option<Timestamp>,
    /// APPROVED and it still stands: the last day it counts as an earlier violation (company setting
    /// `discipline.violation_expiry_days`, as it was when it was recorded). From the next day on it has expired (T-0327).
    pub expires_on: Option<CivilDate>,
    /// HR tells the employee of it; he got no notice from the system (company setting `discipline.tell_by_task`, T-0327).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub tell_by_task: bool,
    /// Only with `tell_by_task`: when he was told. Null: not yet, so he finds it nowhere, his days to answer do not run and the
    /// penalty cannot be approved (409 EMPLOYEE_NOT_TOLD).
    pub told_at: Option<Timestamp>,
    /// Halalas: the wage of a month `daily_wage` and `deduction_amount` were worked out from, as it was when the violation was
    /// recorded. Null for a penalty that takes no money, without a contract, and for violations from before this was kept.
    pub monthly_base: Option<Money>,
    /// The codes of the pay items in `monthly_base`, the basic salary first. Null when that is.
    pub base_items: Option<Vec<String>>,
    /// What the log shows of it (`/v1/discipline/log`).
    #[serde(skip)]
    pub(crate) case: CaseFacts,
}

/// What the log and the employee's own view read besides [`Violation`] (T-0299).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CaseFacts {
    pub(crate) number: i64,
    pub(crate) category: Option<String>,
    pub(crate) severity: Option<ViolationSeverity>,
    /// `HH:MM`.
    pub(crate) occurred_time: Option<String>,
    /// The employee sees the notes and the files.
    pub(crate) shared: bool,
    pub(crate) recorded_by: Option<Uuid>,
    /// The report it came from; its files stay under it.
    pub(crate) report_id: Option<Uuid>,
    /// No task to tell him could be opened (T-0327).
    pub(crate) nobody_to_tell: bool,
    /// Halalas a coming run pays back, for an exemption and a decided objection together.
    pub(crate) refund_due: i64,
    /// Halalas locked runs paid back.
    pub(crate) refunded: i64,
}

impl Violation {
    /// The company's number of it.
    pub fn number(&self) -> i64 {
        self.case.number
    }

    /// HR has still to tell him of it, or decided it before anybody did: nothing shows it to him ([`kept_from`]).
    pub(crate) fn untold(&self) -> bool {
        self.tell_by_task && self.told_at.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationPage {
    pub items: Vec<Violation>,
    pub page: PageInfo,
}

/// The employee's own view of a violation (`/v1/me/violations`, T-0131): what was recorded, the
/// penalty and where it stands, so he can answer it. It leaves out HR's internal fields: the
/// investigation notes, the warnings, and the approval request and payroll run references. A
/// separate type on purpose, so a field added to `Violation` never reaches the employee by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyViolation {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub violation_code: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_name_en: Option<String>,
    pub occurred_on: CivilDate,
    pub discovered_on: CivilDate,
    pub prior_count: i32,
    pub occurrence: i32,
    pub penalty: Penalty,
    pub daily_wage: Money,
    pub deduction_amount: Money,
    pub deducted_amount: Money,
    pub status: ViolationStatus,
    pub deduction_status: DeductionStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// When he was notified of the approved penalty.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub notified_at: Option<Timestamp>,
    /// `YYYY-MM`: the first payroll month the approved money penalty may be deducted in.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub deduct_month: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub deducted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    /// The last day of his statement window; after it the penalty may be decided without his
    /// statement. `null` for violations recorded before T-0142.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub statement_due_on: Option<CivilDate>,
    /// His written statement, `null` until he submits one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub statement: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub statement_submitted_at: Option<Timestamp>,
    /// When he confirmed he read the decision (`POST …/acknowledge`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub acknowledged_at: Option<Timestamp>,
    /// APPROVED: the last day he may object (30 days from `notified_at`, official holidays not
    /// counted). `null` otherwise.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_deadline: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_status: Option<ObjectionStatus>,
    /// The money the penalty takes after his objection was decided (else `deduction_amount`).
    pub effective_amount: Money,
    /// The company's number of it.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub number: i64,
    /// `HH:MM`, when it was given.
    #[cfg_attr(
        feature = "openapi",
        schema(pattern = r"^([01][0-9]|2[0-3]):[0-5][0-9]$")
    )]
    pub occurred_time: Option<String>,
    /// What was written about it, when the company chose to show it (T-0299).
    pub shared_reason: Option<String>,
    /// Its files, when they are shown to him.
    pub attachment_owner_id: Option<Uuid>,
    /// He was exempted from the penalty.
    pub exempted_at: Option<Timestamp>,
    /// What a coming payroll run pays back to him, for an exemption and a decided objection together.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub refund_due: Money,
    /// What payroll runs paid back to him already.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub refunded_amount: Money,
    /// The last day it counts as an earlier violation; from the next day on it has expired. Null while it does not count.
    pub expires_on: Option<CivilDate>,
}

impl From<Violation> for MyViolation {
    fn from(v: Violation) -> Self {
        MyViolation {
            id: v.id,
            employee_id: v.employee_id,
            violation_code: v.violation_code,
            violation_name_ar: v.violation_name_ar,
            violation_name_en: v.violation_name_en,
            occurred_on: v.occurred_on,
            discovered_on: v.discovered_on,
            prior_count: v.prior_count,
            occurrence: v.occurrence,
            penalty: v.penalty,
            daily_wage: v.daily_wage,
            deduction_amount: v.deduction_amount,
            deducted_amount: v.deducted_amount,
            status: v.status,
            deduction_status: v.deduction_status,
            decided_at: v.decided_at,
            notified_at: v.notified_at,
            deduct_month: v.deduct_month,
            deducted_at: v.deducted_at,
            created_at: v.created_at,
            statement_due_on: v.statement_due_on,
            statement: v.statement,
            statement_submitted_at: v.statement_submitted_at,
            acknowledged_at: v.acknowledged_at,
            objection_deadline: v.objection_deadline,
            objection_id: v.objection_id,
            objection_status: v.objection_status,
            effective_amount: v.effective_amount,
            number: v.case.number,
            occurred_time: v.case.occurred_time,
            shared_reason: v.investigation_notes.filter(|_| v.case.shared),
            attachment_owner_id: v.case.shared.then_some(v.case.report_id.unwrap_or(v.id)),
            exempted_at: v.exempted_at,
            refund_due: Money::from_halalas(v.case.refund_due),
            refunded_amount: Money::from_halalas(v.case.refunded),
            expires_on: v.expires_on,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyViolationPage {
    pub items: Vec<MyViolation>,
    pub page: PageInfo,
}

/// Which penalty would apply (nothing is written).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PenaltyPreviewInput {
    pub employee_id: Uuid,
    pub violation_code: String,
    pub occurred_on: CivilDate,
}

/// Record a violation.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationInput {
    pub employee_id: Uuid,
    /// An active type of `/v1/discipline/violation-types`.
    pub violation_code: String,
    /// Not after today, not before the hire date, at most a year back.
    pub occurred_on: CivilDate,
    /// When the company learned of it; default today. Between `occurred_on` and today, and at most
    /// 30 days ago (Labour Law Art. 69, else 422 DISCOVERED_OVER_30_DAYS_AGO).
    pub discovered_on: Option<CivilDate>,
    /// The investigation (the employee's statement and the findings), at most 4000 characters. Needed when the rule asks for a
    /// reason (400 REQUIRED).
    pub investigation_notes: Option<String>,
    /// `HH:MM` (T-0299).
    #[cfg_attr(
        feature = "openapi",
        schema(pattern = r"^([01][0-9]|2[0-3]):[0-5][0-9]$")
    )]
    pub occurred_time: Option<String>,
    /// Default: the one of the rule.
    pub severity: Option<ViolationSeverity>,
    /// Show him the notes and the files. Default false.
    pub share_with_employee: Option<bool>,
    /// Files sent before under an id of the client (`owner_type=unsent`), at most 10.
    pub attachment_file_ids: Option<Vec<Uuid>>,
}

/// `HH:MM`, hours 00 to 23.
pub(crate) fn time_of(text: Option<&str>) -> Result<Option<NaiveTime>, kernel::FieldError> {
    text.map(|text| {
        NaiveTime::parse_from_str(text, "%H:%M")
            .ok()
            .filter(|_| text.len() == 5)
            .ok_or_else(|| field_error("occurred_time", "INVALID_FORMAT"))
    })
    .transpose()
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct ViolationFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<ViolationStatus>,
}

// --- the proposal -------------------------------------------------------------------------------

pub(crate) struct Facts {
    pub(crate) occurred_on: NaiveDate,
    pub(crate) discovered_on: NaiveDate,
    pub(crate) notes: Option<String>,
}

fn check_dates(
    occurred_on: NaiveDate,
    discovered_on: Option<NaiveDate>,
    today: NaiveDate,
    employee: &EmployeeFacts,
    problems: &mut Vec<kernel::FieldError>,
) -> NaiveDate {
    if occurred_on > today {
        problems.push(field_error("occurred_on", "IN_THE_FUTURE"));
    } else if (today - occurred_on).num_days() > MAX_BACKDATE_DAYS {
        problems.push(field_error("occurred_on", "TOO_FAR_BACK"));
    }
    if occurred_on < employee.hire_date {
        problems.push(field_error("occurred_on", "BEFORE_HIRE_DATE"));
    }
    let discovered = discovered_on.unwrap_or(today);
    if discovered < occurred_on {
        problems.push(field_error("discovered_on", "BEFORE_OCCURRED_ON"));
    } else if discovered > today {
        problems.push(field_error("discovered_on", "IN_THE_FUTURE"));
    } else if (today - discovered).num_days() > DISCOVERY_WINDOW_DAYS {
        problems.push(field_error("discovered_on", "DISCOVERED_OVER_30_DAYS_AGO"));
    }
    discovered
}

/// The active rule `code` that applies to `employee`, held until the commit, or the refusal of `violation_code`.
pub(crate) async fn active_rule(
    module: &Discipline,
    tx: &mut TenantTx,
    code: &str,
    employee: Uuid,
) -> Result<ViolationType, AppError> {
    crate::types::keep(tx, code).await?;
    let rule = find(tx, code)
        .await?
        .ok_or_else(|| invalid("violation_code", "UNKNOWN"))?;
    if !rule.active {
        return Err(invalid("violation_code", "INACTIVE"));
    }
    if !crate::audience::applies(module, tx, &rule, employee).await? {
        return Err(invalid("violation_code", "NOT_FOR_EMPLOYEE"));
    }
    Ok(rule)
}

/// [`propose_by`] with rule `code`, for demo data: whether it is active and applies to him is not asked.
pub(crate) async fn propose(
    tx: &mut TenantTx,
    wage: &dyn PenaltyWage,
    employee: &EmployeeFacts,
    code: &str,
    facts: &Facts,
) -> Result<PenaltyProposal, AppError> {
    let rule = find(tx, code)
        .await?
        .ok_or_else(|| invalid("violation_code", "UNKNOWN"))?;
    propose_by(tx, wage, employee, &rule, facts).await
}

/// Computes the proposal in the caller's transaction (permission already checked, inputs valid).
pub(crate) async fn propose_by(
    tx: &mut TenantTx,
    wage: &dyn PenaltyWage,
    employee: &EmployeeFacts,
    violation_type: &ViolationType,
    facts: &Facts,
) -> Result<PenaltyProposal, AppError> {
    let code = violation_type.code.as_str();
    // Labour Law Art. 68: a repeat counts only after the worker was notified of the earlier
    // penalty, and only until that one expires ([`last_day`]). So: the APPROVED penalties of the type
    // notified (else decided; Riyadh calendar day) up to the occurrence and not expired on it. Pending ones were never notified and do not count (T-0128); one voided
    // by an ACCEPTED objection no longer counts either (T-0142), nor one he was exempted from (T-0299).
    let prior: i64 = sqlx::query_scalar(concat!(
        "SELECT count(*) FROM discipline_violations v WHERE v.tenant_id = $1 AND v.employee_id = $2 \
           AND v.violation_code = $3 AND v.status = 'APPROVED' AND ",
        notified_day!(),
        " <= $4 AND ",
        last_day!(),
        " >= $4 \
           AND NOT EXISTS (SELECT 1 FROM discipline_objections o WHERE o.tenant_id = v.tenant_id \
                           AND o.violation_id = v.id AND o.status = 'ACCEPTED') \
           AND NOT EXISTS (SELECT 1 FROM discipline_exemptions x WHERE x.tenant_id = v.tenant_id \
                           AND x.violation_id = v.id)",
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(code)
    .bind(facts.occurred_on)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count prior violations"))?;
    let occurrence = occurrence(prior, violation_type.penalties.len());
    let index = usize::try_from(occurrence - 1).unwrap_or(0);
    let penalty = *violation_type
        .penalties
        .get(index)
        .ok_or_else(AppError::internal)?;
    let paid = people::payroll::employees_for_period(
        tx,
        employee.legal_entity_id,
        facts.occurred_on,
        facts.occurred_on,
        Some(employee.id),
    )
    .await?
    .into_iter()
    .find(|e| e.contract.is_some());
    let basic = paid
        .as_ref()
        .and_then(|e| e.contract)
        .map(|c| c.basic_salary);
    let mut warnings = Vec::new();
    let takes_money = matches!(
        penalty.kind,
        PenaltyKind::Deduction | PenaltyKind::Suspension
    );
    if takes_money && basic.is_none() {
        warnings.push("NO_CONTRACT".to_owned());
    }
    if penalty.kind.is_dismissal() {
        warnings.push("DISMISSAL_NEEDS_EOS".to_owned());
    }
    if violation_type.needs_verification {
        warnings.push("TABLE_NEEDS_VERIFICATION".to_owned());
    }
    let mut monthly = basic.unwrap_or(0);
    let mut base = None;
    if let Some(paid) = paid.as_ref().filter(|_| takes_money) {
        let mut items = vec![crate::BASIC_ITEM.to_owned()];
        match wage.monthly(tx, paid, facts.occurred_on).await? {
            MonthlyWage::Basic => {}
            MonthlyWage::Of {
                monthly: amount,
                items: of,
            } => {
                monthly = amount.max(0);
                items = of;
            }
            MonthlyWage::NotWorkedOut => warnings.push("PENALTY_BASE_NOT_WORKED_OUT".to_owned()),
        }
        base = Some(PenaltyBase { monthly, items });
    }
    Ok(PenaltyProposal {
        employee_id: employee.id,
        violation_code: code.to_owned(),
        occurred_on: CivilDate::from_naive(facts.occurred_on),
        prior_count: i32::try_from(prior).unwrap_or(i32::MAX),
        occurrence,
        penalty,
        daily_wage: Money::from_halalas(daily_wage(monthly)),
        deduction_amount: Money::from_halalas(penalty.amount(monthly)),
        warnings,
        base,
    })
}

/// Needs `discipline.violation.record` on the employee. Nothing is written except the first-use
/// seed of the table.
pub async fn preview(
    module: &Discipline,
    caller: &Caller<'_>,
    input: &PenaltyPreviewInput,
) -> Result<PenaltyProposal, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee =
        require_on_employee(&mut tx, caller, VIOLATION_RECORD, input.employee_id).await?;
    forbid_own_record(&mut tx, caller, input.employee_id).await?;
    let today = module.today();
    let mut problems = Vec::new();
    let occurred_on = input.occurred_on.as_naive();
    let discovered_on = check_dates(occurred_on, None, today, &employee, &mut problems);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    let facts = Facts {
        occurred_on,
        discovered_on,
        notes: None,
    };
    let wage = module.penalty_wage.as_ref();
    let rule = active_rule(module, &mut tx, &input.violation_code, employee.id).await?;
    let proposal = propose_by(&mut tx, wage, &employee, &rule, &facts).await?;
    tx.commit().await?;
    Ok(proposal)
}

// --- record -------------------------------------------------------------------------------------

/// Needs `discipline.violation.record` on the employee (and the approvals submit-on-behalf
/// permission). 422 unknown / inactive type, bad dates, inactive employee, notes. Writes the
/// violation with the frozen proposal and submits the approvals request (subject = the employee,
/// entity = the violation) in ONE transaction; concurrent recordings for one employee are
/// serialised so the repeat count is exact. Audited (never the notes).
pub async fn record(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ViolationInput,
) -> Result<Violation, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee =
        require_on_employee(&mut tx, caller, VIOLATION_RECORD, input.employee_id).await?;
    forbid_own_record(&mut tx, caller, input.employee_id).await?;
    let today = module.today();
    let mut problems = Vec::new();
    let occurred_on = input.occurred_on.as_naive();
    let discovered_on = check_dates(
        occurred_on,
        input.discovered_on.map(|d| d.as_naive()),
        today,
        &employee,
        &mut problems,
    );
    if !employee.active {
        problems.push(field_error("employee_id", "INACTIVE"));
    }
    let notes = input.investigation_notes.as_deref().unwrap_or("").trim();
    if notes.chars().count() > MAX_NOTES {
        problems.push(field_error("investigation_notes", "TOO_LONG"));
    }
    let time = time_of(input.occurred_time.as_deref()).unwrap_or_else(|problem| {
        problems.push(problem);
        None
    });
    let files = input.attachment_file_ids.as_deref().unwrap_or_default();
    if files.len() > MAX_FILES {
        problems.push(field_error("attachment_file_ids", "TOO_MANY"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    let rule = active_rule(module, &mut tx, &input.violation_code, employee.id).await?;
    if rule.attachments_required && files.is_empty() {
        return Err(invalid("attachment_file_ids", "REQUIRED"));
    }
    if rule.reason_required && notes.is_empty() {
        return Err(invalid("investigation_notes", "REQUIRED"));
    }
    severities::check(&mut tx, input.severity.as_ref(), rule.severity.as_ref()).await?;
    let new = NewCase {
        employee: &employee,
        severity: input.severity.clone().or_else(|| rule.severity.clone()),
        rule: &rule,
        facts: Facts {
            occurred_on,
            discovered_on,
            notes: Some(notes.to_owned()),
        },
        time,
        shared: input.share_with_employee.unwrap_or(false),
        reported: false,
    };
    let opened = open_case(module, &mut tx, caller, meta, &new).await?;
    crate::attachments::take(&mut tx, caller, meta, opened.id, files).await?;
    // The written notice of the charge (Art. 71) in-app: kind + ids + the statement deadline only. Or the task for HR.
    crate::case::charge(&mut tx, &opened, &employee).await?;
    let mut created = load(&mut tx, opened.id)
        .await?
        .ok_or_else(AppError::internal)?;
    hide_own_notes(&mut tx, caller, std::slice::from_mut(&mut created)).await?;
    tx.commit().await?;
    Ok(created)
}

/// A violation about to be recorded; everything about it was checked.
pub(crate) struct NewCase<'a> {
    pub(crate) employee: &'a EmployeeFacts,
    pub(crate) rule: &'a ViolationType,
    pub(crate) facts: Facts,
    pub(crate) severity: Option<ViolationSeverity>,
    pub(crate) time: Option<NaiveTime>,
    pub(crate) shared: bool,
    /// From an approved report: who reported it may lack the right to send penalties, and need not hold it (T-0299).
    pub(crate) reported: bool,
}

/// A violation just recorded; the employee does not know of it yet ([`crate::case::charge`]).
pub(crate) struct OpenedCase {
    pub(crate) id: Uuid,
    /// The last day of the statement window, counted from the recording.
    pub(crate) statement_due_on: NaiveDate,
    /// HR tells him, not the system.
    pub(crate) tell_by_task: bool,
}

/// Writes the violation with its frozen penalty and sends the penalty for approval in the name of `caller`. The charge is
/// not notified yet.
pub(crate) async fn open_case(
    module: &Discipline,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    new: &NewCase<'_>,
) -> Result<OpenedCase, AppError> {
    let (employee, facts) = (new.employee, &new.facts);
    let today = module.today();
    // One recording per employee at a time: the repeat count must see every earlier one.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('discipline:' || $1::text, 0))")
        .bind(employee.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock employee violations"))?;
    let wage = module.penalty_wage.as_ref();
    let proposal = propose_by(tx, wage, employee, new.rule, facts).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // The employee's statement window (T-0142), frozen on the violation; the holiday list the
    // objection deadline reads is seeded with the leave setup.
    // How long it counts, who tells him and what the money was worked out from are frozen too (T-0327). When HR tells him, his
    // days start with that ([`crate::case::tell`]) and the day written here holds for nobody.
    let settings = tenancy::current_settings(tx).await?;
    let statement_due_on =
        deadlines::statement_due_on(today, settings.discipline_statement_window_days);
    let expiry_days = i16::try_from(settings.discipline_violation_expiry_days)
        .map_err(|_| AppError::internal())?;
    let tell_by_task = settings.discipline_tell_by_task;
    leave::ensure_setup(tx).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
         prior_count, occurrence, penalty_kind, deduction_bp, suspension_days, daily_wage, deduction_amount, \
         investigation_notes, warnings, statement_due_on, recorded_by_membership_id, severity, occurred_time, \
         share_with_employee, expiry_days, tell_by_task, monthly_base, base_items) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23) \
         RETURNING id",
    )
    .bind(tenant)
    .bind(employee.id)
    .bind(&proposal.violation_code)
    .bind(facts.occurred_on)
    .bind(facts.discovered_on)
    .bind(proposal.prior_count)
    .bind(proposal.occurrence)
    .bind(proposal.penalty.kind.db_value())
    .bind(proposal.penalty.deduction_bp)
    .bind(proposal.penalty.suspension_days)
    .bind(proposal.daily_wage.halalas())
    .bind(proposal.deduction_amount.halalas())
    .bind(&facts.notes)
    .bind(&proposal.warnings)
    .bind(statement_due_on)
    .bind(caller.principal.membership_id)
    .bind(new.severity.as_ref().map(ViolationSeverity::as_str))
    .bind(new.time)
    .bind(new.shared)
    .bind(expiry_days)
    .bind(tell_by_task)
    .bind(proposal.base.as_ref().map(|base| base.monthly))
    .bind(proposal.base.as_ref().map(|base| &base.items))
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert violation"))?;
    let request = SubmitInput {
        request_type_code: APPROVAL_TYPE_CODE.to_owned(),
        subject_ref: Some(employee.id),
        entity_ref: Some(id),
        facts: Some(json!({
            "violation_code": proposal.violation_code, "occurrence": proposal.occurrence,
            "penalty_kind": proposal.penalty.kind.db_value(),
            "deduction_amount": proposal.deduction_amount.halalas(),
        })),
    };
    let engine = &module.approvals;
    let approval = if tell_by_task {
        // He hears nothing of it from the approvals either, until he was told.
        approvals::requests::submit_in_untold(engine, tx, caller, meta, &request, new.reported)
            .await?
    } else if new.reported {
        approvals::requests::submit_in_allowed(engine, tx, caller, meta, &request).await?
    } else {
        approvals::requests::submit_in(engine, tx, caller, meta, &request).await?
    };
    sqlx::query(
        "UPDATE discipline_violations SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(approval.id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("link approval request"))?;
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: VIOLATION_RECORDED,
            entity_type: "discipline_violation",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee.id, "violation_code": proposal.violation_code,
                "occurred_on": facts.occurred_on, "severity": new.severity, "shared": new.shared, "occurrence": proposal.occurrence,
                "penalty": proposal.penalty, "deduction_amount": proposal.deduction_amount,
                "approval_request_id": approval.id, "statement_due_on": (!tell_by_task).then_some(statement_due_on),
                "expiry_days": expiry_days, "tell_by_task": tell_by_task,
            })),
        },
    )
    .await?;
    Ok(OpenedCase {
        id,
        statement_due_on,
        tell_by_task,
    })
}

// --- read ---------------------------------------------------------------------------------------

/// The HR views carry the internal investigation notes and warnings, so a caller reads his OWN
/// violations through them only if he may also record violations on himself (HR); everyone else
/// reads his own through [`list_own`] (`/v1/me/violations`, the [`MyViolation`] view). 403
/// otherwise (T-0131).
pub(crate) async fn forbid_self_read(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(employee_id) {
        require_on_employee(tx, caller, VIOLATION_RECORD, employee_id).await?;
    }
    Ok(())
}

/// What the violation nobody told him of yet is to the employee himself, whatever he may do for others: not there (T-0327). Also
/// when it was rejected or cancelled before anybody told him. `own`: the employee record of the reader.
pub(crate) fn kept_from(violation: &Violation, own: Option<Uuid>) -> bool {
    violation.untold() && own == Some(violation.employee_id)
}

/// 404 when `violation` is one of `caller`'s own that he was not told of ([`kept_from`]).
pub(crate) async fn forbid_untold(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    violation: &Violation,
) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if kept_from(violation, own) {
        return Err(AppError::not_found());
    }
    Ok(())
}

/// Nobody records a violation (or previews its penalty) on his own employee record, whatever his
/// role, the company owner included (conflict of interest, card T-0136). Checked after the
/// permission check, so an outsider learns nothing new. 400 `employee_id` / `OWN_VIOLATION_RECORD`.
pub(crate) async fn forbid_own_record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(employee_id) {
        return Err(AppError::validation(vec![field_error(
            "employee_id",
            crate::OWN_VIOLATION_RECORD,
        )]));
    }
    Ok(())
}

/// THE one place that decides who reads the free text about a violation in the HR views (T-0136, decision
/// t131-2): never the employee the violation concerns, even when he holds the HR permissions.
/// Blanks `investigation_notes` and `waive_reason` of every violation of the caller's own employee record (his
/// membership's link); a caller without a link, and other employees' violations, keep them. Every
/// response that carries `Violation` passes through here.
pub(crate) async fn hide_own_notes(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    violations: &mut [Violation],
) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if let Some(own) = own {
        violations
            .iter_mut()
            .filter(|v| v.employee_id == own)
            .for_each(|v| {
                v.investigation_notes = None;
                v.waive_reason = None;
            });
    }
    Ok(())
}

/// Needs `discipline.violation.read` on the violation's employee; one's own violation also needs
/// `discipline.violation.record` on oneself (see `forbid_self_read`). 404 unknown, and for one's own before one was told of it.
pub async fn get(
    module: &Discipline,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Violation, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, VIOLATION_READ).await?;
    let mut found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    forbid_untold(&mut tx, caller, &found).await?;
    require_on_employee(&mut tx, caller, VIOLATION_READ, found.employee_id).await?;
    forbid_self_read(&mut tx, caller, found.employee_id).await?;
    hide_own_notes(&mut tx, caller, std::slice::from_mut(&mut found)).await?;
    tx.commit().await?;
    Ok(found)
}

/// With `employee_id`: needs `discipline.violation.read` on that employee (one's own also needs
/// `discipline.violation.record` on oneself); without it: company-wide read (scope ALL). Newest
/// first. One's own are left out until one was told of them.
pub async fn list(
    module: &Discipline,
    caller: &Caller<'_>,
    filter: ViolationFilter,
    page: &PageRequest,
) -> Result<ViolationPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match filter.employee_id {
        Some(employee) => {
            require_on_employee(&mut tx, caller, VIOLATION_READ, employee).await?;
            forbid_self_read(&mut tx, caller, employee).await?;
        }
        None => caller.require(&mut tx, VIOLATION_READ).await?,
    }
    let me = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(&mut tx, me).await?;
    let mut result = fetch_page(&mut tx, &filter, own, after, page.limit).await?;
    hide_own_notes(&mut tx, caller, &mut result.items).await?;
    tx.commit().await?;
    Ok(result)
}

/// One page of violations matching `filter` (no permission check: the callers checked theirs), without those of the reader's own
/// employee record `own` that he was not told of ([`kept_from`]).
async fn fetch_page(
    tx: &mut TenantTx,
    filter: &ViolationFilter,
    own: Option<Uuid>,
    after: Option<(DateTime<Utc>, Uuid)>,
    limit: u32,
) -> Result<ViolationPage, AppError> {
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        violation_columns!(),
        " FROM discipline_violations v",
        type_join!(),
        " WHERE v.tenant_id = $1 \
           AND ($2::uuid IS NULL OR v.employee_id = $2) AND ($3::text IS NULL OR v.status = $3) \
           AND ($4::timestamptz IS NULL OR (v.created_at, v.id) < ($4, $5)) \
           AND NOT (v.employee_id IS NOT DISTINCT FROM $7 AND v.tell_by_task AND v.told_at IS NULL) \
         ORDER BY v.created_at DESC, v.id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.status.map(ViolationStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(limit) + 1)
    .bind(own)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list violations"))?;
    let mut items = rows
        .iter()
        .map(to_violation)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode violation"))?;
    fill_deadlines(tx, &mut items).await?;
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.created_at.as_datetime().timestamp_micros(),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(ViolationPage { items, page })
}

/// Needs `discipline.violation.read` at any scope (T-0126 self-service). The caller's OWN
/// violations, newest first; an empty page when the caller is not linked to an employee. Never
/// another employee's, whatever the caller's scope. The employee view ([`MyViolation`]): no
/// investigation notes or other HR-internal fields. PENDING_APPROVAL ones are listed too, so he
/// can answer them, but for those HR has still to tell him of (T-0327).
pub async fn list_own(
    module: &Discipline,
    caller: &Caller<'_>,
    status: Option<ViolationStatus>,
    page: &PageRequest,
) -> Result<MyViolationPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, VIOLATION_READ).await?;
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    let result = match own {
        // The filter is always the caller's own employee: no other employee's row can match.
        Some(employee) => {
            let filter = ViolationFilter {
                employee_id: Some(employee),
                status,
            };
            let found = fetch_page(&mut tx, &filter, own, after, page.limit).await?;
            MyViolationPage {
                items: found.items.into_iter().map(MyViolation::from).collect(),
                page: found.page,
            }
        }
        None => MyViolationPage {
            items: Vec::new(),
            page: PageInfo::last(),
        },
    };
    tx.commit().await?;
    Ok(result)
}

pub(crate) fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Violation>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        violation_columns!(),
        " FROM discipline_violations v",
        type_join!(),
        " WHERE v.tenant_id = $1 AND v.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find violation"))?;
    let mut found = row
        .as_ref()
        .map(to_violation)
        .transpose()
        .map_err(query_failed("decode violation"))?;
    if let Some(found) = found.as_mut() {
        fill_deadlines(tx, std::slice::from_mut(found)).await?;
    }
    Ok(found)
}

/// The violations `ids`, in that order; one that is gone is left out. Their `objection_deadline` is not filled.
pub(crate) async fn load_many(tx: &mut TenantTx, ids: &[Uuid]) -> Result<Vec<Violation>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        violation_columns!(),
        " FROM discipline_violations v",
        type_join!(),
        " WHERE v.tenant_id = $1 AND v.id = ANY($2)"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read violations of the log"))?;
    let mut found = rows
        .iter()
        .map(to_violation)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode violation"))?;
    found.sort_by_key(|violation| ids.iter().position(|id| *id == violation.id));
    Ok(found)
}

fn to_violation(row: &sqlx::postgres::PgRow) -> Result<Violation, sqlx::Error> {
    let decode = |what: &'static str| sqlx::Error::Decode(what.into());
    let kind: String = row.try_get("penalty_kind")?;
    let status: String = row.try_get("status")?;
    let status = ViolationStatus::from_db(&status).ok_or_else(|| decode("unknown status"))?;
    let occurred: NaiveDate = row.try_get("occurred_on")?;
    let discovered: NaiveDate = row.try_get("discovered_on")?;
    let deduct_month: Option<NaiveDate> = row.try_get("deduct_month")?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let amount: i64 = row.try_get("deduction_amount")?;
    let payroll_run_id: Option<Uuid> = row.try_get("payroll_run_id")?;
    let deducted_at = at("deducted_at")?;
    let waived_at = at("waived_at")?;
    // A row deducted before migration 0024 took its whole amount at once.
    // (A row deducted after T-0142 at an AMENDED amount has deducted_at with a smaller total.)
    let total: i64 = row.try_get("deducted_total")?;
    let deducted = if deducted_at.is_some() && total == 0 {
        amount
    } else {
        total
    };
    let objection_status: Option<String> = row.try_get("objection_status")?;
    let objection_status = objection_status
        .as_deref()
        .map(|s| ObjectionStatus::from_db(s).ok_or_else(|| decode("unknown objection status")))
        .transpose()?;
    let outcome: Option<i64> = row.try_get("outcome_amount")?;
    let effective = outcome.map_or(amount, |o| o.min(amount));
    let deduction_status = match status {
        _ if amount == 0 => DeductionStatus::None,
        ViolationStatus::PendingApproval => DeductionStatus::Pending,
        ViolationStatus::Rejected | ViolationStatus::Cancelled => DeductionStatus::Cancelled,
        ViolationStatus::Approved if deducted_at.is_some() => DeductionStatus::Deducted,
        ViolationStatus::Approved if waived_at.is_some() => DeductionStatus::Cancelled,
        ViolationStatus::Approved if payroll_run_id.is_some() => DeductionStatus::InPayroll,
        ViolationStatus::Approved if objection_status == Some(ObjectionStatus::Submitted) => {
            DeductionStatus::OnHold
        }
        ViolationStatus::Approved if deducted >= effective && deducted == 0 => {
            DeductionStatus::Cancelled
        }
        ViolationStatus::Approved if deducted >= effective => DeductionStatus::Deducted,
        ViolationStatus::Approved => DeductionStatus::Scheduled,
    };
    // What is owed back: taken above the objection's decision, and what an exemption gives back of the rest.
    let objection_refunded: i64 = row
        .try_get::<Option<i64>, _>("objection_refunded")?
        .unwrap_or(0);
    let exemption_refunded: i64 = row
        .try_get::<Option<i64>, _>("exemption_refunded")?
        .unwrap_or(0);
    let by_objection = outcome.map_or(0, |o| (deducted - o - objection_refunded).max(0));
    let by_exemption = match row.try_get::<Option<String>, _>("taken_money")?.as_deref() {
        Some("REFUND") => row.try_get::<i64, _>("taken_amount")? - exemption_refunded,
        _ => 0,
    };
    let refund_due = by_objection + by_exemption;
    let refunded = objection_refunded + exemption_refunded;
    let tell_by_task: bool = row.try_get("tell_by_task")?;
    let told_at = at("told_at")?;
    // Until HR told him his days to answer do not run, so there is no last one.
    let statement_due_on: Option<NaiveDate> = row
        .try_get::<Option<NaiveDate>, _>("statement_due_on")?
        .filter(|_| !tell_by_task || told_at.is_some());
    let notes: String = row.try_get("investigation_notes")?;
    let statement_at: Option<DateTime<Utc>> = row.try_get("statement_at")?;
    let decision_due_on = (status == ViolationStatus::PendingApproval)
        .then_some(statement_due_on)
        .flatten()
        .map(|due| deadlines::decision_due_on(due, statement_at.map(deadlines::riyadh_day)));
    Ok(Violation {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        violation_code: row.try_get("violation_code")?,
        violation_name_ar: row.try_get("name_ar")?,
        violation_name_en: row.try_get("name_en")?,
        occurred_on: CivilDate::from_naive(occurred),
        discovered_on: CivilDate::from_naive(discovered),
        prior_count: row.try_get("prior_count")?,
        occurrence: row.try_get("occurrence")?,
        penalty: Penalty {
            kind: PenaltyKind::from_db(&kind).ok_or_else(|| decode("unknown penalty"))?,
            deduction_bp: row.try_get("deduction_bp")?,
            suspension_days: row.try_get("suspension_days")?,
        },
        daily_wage: Money::from_halalas(row.try_get("daily_wage")?),
        deduction_amount: Money::from_halalas(amount),
        deducted_amount: Money::from_halalas(deducted),
        investigation_notes: Some(notes).filter(|notes| !notes.is_empty()),
        warnings: row.try_get("warnings")?,
        status,
        deduction_status,
        approval_request_id: row.try_get("approval_request_id")?,
        decided_at: at("decided_at")?,
        notified_at: at("notified_at")?,
        deduct_month: deduct_month.map(|m| format!("{:04}-{:02}", m.year(), m.month())),
        payroll_run_id,
        deducted_at,
        waived_at,
        waive_reason: row.try_get("waive_reason")?,
        created_at: Timestamp::from_datetime(created),
        statement_due_on: statement_due_on.map(CivilDate::from_naive),
        statement: row.try_get("statement")?,
        statement_submitted_at: at("statement_at")?,
        acknowledged_at: at("acknowledged_at")?,
        exempted_at: at("exempted_at")?,
        expires_on: row
            .try_get::<Option<NaiveDate>, _>("expires_on")?
            .map(CivilDate::from_naive),
        tell_by_task,
        told_at,
        monthly_base: row
            .try_get::<Option<i64>, _>("monthly_base")?
            .map(Money::from_halalas),
        base_items: row.try_get("base_items")?,
        // Filled by `fill_deadlines` (it reads the holiday list).
        objection_deadline: None,
        objection_id: row.try_get("objection_id")?,
        objection_status,
        effective_amount: Money::from_halalas(effective),
        decision_due_on: decision_due_on.map(CivilDate::from_naive),
        case: CaseFacts {
            number: row.try_get("number")?,
            category: row.try_get("category")?,
            severity: ViolationSeverity::from_row(row)?,
            occurred_time: row
                .try_get::<Option<NaiveTime>, _>("occurred_time")?
                .map(|time| time.format("%H:%M").to_string()),
            shared: row.try_get("share_with_employee")?,
            recorded_by: row.try_get("recorded_by_membership_id")?,
            report_id: row.try_get("report_id")?,
            nobody_to_tell: row.try_get("nobody_to_tell")?,
            refund_due,
            refunded,
        },
    })
}

/// The instant the employee was notified of an APPROVED decision (rows approved before T-0128:
/// the decision time).
pub(crate) fn notified_instant(v: &Violation) -> Option<DateTime<Utc>> {
    (v.status == ViolationStatus::Approved)
        .then(|| v.notified_at.or(v.decided_at))
        .flatten()
        .map(|t| t.as_datetime())
}

/// Sets `objection_deadline` of the APPROVED violations (one holiday read for the page).
pub(crate) async fn fill_deadlines(
    tx: &mut TenantTx,
    violations: &mut [Violation],
) -> Result<(), AppError> {
    let days: Vec<NaiveDate> = violations
        .iter()
        .filter_map(notified_instant)
        .map(deadlines::riyadh_day)
        .collect();
    let (Some(first), Some(last)) = (days.iter().min(), days.iter().max()) else {
        return Ok(());
    };
    let holidays = deadlines::holidays_from(tx, *first, *last).await?;
    for v in violations.iter_mut() {
        v.objection_deadline = notified_instant(v).map(|at| {
            CivilDate::from_naive(deadlines::objection_deadline(
                deadlines::riyadh_day(at),
                &holidays,
            ))
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn employee(hire: NaiveDate) -> EmployeeFacts {
        EmployeeFacts {
            id: Uuid::nil(),
            membership_id: None,
            legal_entity_id: Uuid::nil(),
            org_unit_id: None,
            manager_id: None,
            active: true,
            hire_date: hire,
            end_date: None,
            gender: "MALE".into(),
        }
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn dates_are_checked() {
        let today = day(2026, 12, 12);
        let who = employee(day(2026, 6, 1));
        let mut problems = Vec::new();
        assert_eq!(
            check_dates(day(2026, 12, 1), None, today, &who, &mut problems),
            today
        );
        assert!(problems.is_empty());
        check_dates(
            day(2026, 12, 13),
            Some(day(2026, 12, 14)),
            today,
            &who,
            &mut problems,
        );
        check_dates(
            day(2026, 5, 1),
            Some(day(2026, 4, 30)),
            today,
            &who,
            &mut problems,
        );
        let codes: Vec<_> = problems.into_iter().map(|p| (p.field, p.code)).collect();
        assert_eq!(
            codes,
            vec![
                ("occurred_on".to_owned(), "IN_THE_FUTURE".to_owned()),
                ("discovered_on".to_owned(), "IN_THE_FUTURE".to_owned()),
                ("occurred_on".to_owned(), "BEFORE_HIRE_DATE".to_owned()),
                ("discovered_on".to_owned(), "BEFORE_OCCURRED_ON".to_owned()),
            ]
        );
    }

    #[test]
    fn a_violation_discovered_over_30_days_ago_is_refused() {
        // Labour Law Art. 69 (T-0128): 30 days ago is still allowed, 31 is not.
        let today = day(2026, 12, 12);
        let who = employee(day(2026, 1, 1));
        let mut problems = Vec::new();
        check_dates(
            day(2026, 11, 1),
            Some(day(2026, 11, 12)),
            today,
            &who,
            &mut problems,
        );
        assert!(problems.is_empty());
        check_dates(
            day(2026, 11, 1),
            Some(day(2026, 11, 11)),
            today,
            &who,
            &mut problems,
        );
        let codes: Vec<_> = problems.into_iter().map(|p| (p.field, p.code)).collect();
        assert_eq!(
            codes,
            vec![(
                "discovered_on".to_owned(),
                "DISCOVERED_OVER_30_DAYS_AGO".to_owned()
            )]
        );
    }

    #[test]
    fn statuses_round_trip() {
        for status in [
            ViolationStatus::PendingApproval,
            ViolationStatus::Approved,
            ViolationStatus::Rejected,
            ViolationStatus::Cancelled,
        ] {
            assert_eq!(ViolationStatus::from_db(status.db_value()), Some(status));
        }
    }
}
