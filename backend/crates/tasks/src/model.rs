//! The API shapes of the tasks module (contract `contracts/openapi.yaml`, tag `tasks`). Stable
//! English codes (ADR-0005); dates as [`CivilDate`], instants as [`Timestamp`], money in halalas.

use approvals::form::FormField;
use kernel::{CivilDate, EmployeeRef, Money, PageInfo, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// The database / wire codes of a closed code list (the enum itself is declared with
/// `rename_all = "SCREAMING_SNAKE_CASE"`; the unit test proves wire code == stored code).
macro_rules! codes {
    ($name:ident { $($variant:ident = $code:literal),+ $(,)? }) => {
        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),+];

            pub const fn db_value(self) -> &'static str {
                match self {
                    $($name::$variant => $code),+
                }
            }

            pub fn from_db(value: &str) -> Option<Self> {
                match value {
                    $($code => Some($name::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

/// OPEN (new), IN_PROGRESS, WAITING (reason shown), DONE, CANCELLED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskState {
    Open,
    InProgress,
    Waiting,
    Done,
    Cancelled,
}

codes!(TaskState {
    Open = "OPEN",
    InProgress = "IN_PROGRESS",
    Waiting = "WAITING",
    Done = "DONE",
    Cancelled = "CANCELLED",
});

impl TaskState {
    /// Not DONE / CANCELLED.
    pub const fn is_open(self) -> bool {
        matches!(
            self,
            TaskState::Open | TaskState::InProgress | TaskState::Waiting
        )
    }
}

/// The open states, as stored.
pub const OPEN_STATES: [&str; 3] = ["OPEN", "IN_PROGRESS", "WAITING"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskPriority {
    Low,
    Normal,
    High,
    Urgent,
}

codes!(TaskPriority {
    Low = "LOW",
    Normal = "NORMAL",
    High = "HIGH",
    Urgent = "URGENT",
});

/// What opened the task (MANUAL = a person; the others = an automatic rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskSource {
    Manual,
    Request,
    Leave,
    Loan,
    Custody,
    Letter,
    Violation,
    Payroll,
    Onboarding,
    Offboarding,
    Document,
}

codes!(TaskSource {
    Manual = "MANUAL",
    Request = "REQUEST",
    Leave = "LEAVE",
    Loan = "LOAN",
    Custody = "CUSTODY",
    Letter = "LETTER",
    Violation = "VIOLATION",
    Payroll = "PAYROLL",
    Onboarding = "ONBOARDING",
    Offboarding = "OFFBOARDING",
    Document = "DOCUMENT",
});

/// The kind of record a task is linked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskRecordType {
    Request,
    LeaveRequest,
    Loan,
    CustodyAssignment,
    Letter,
    Violation,
    PayrollRun,
    EosSettlement,
    IdentityDocument,
    Employee,
}

codes!(TaskRecordType {
    Request = "REQUEST",
    LeaveRequest = "LEAVE_REQUEST",
    Loan = "LOAN",
    CustodyAssignment = "CUSTODY_ASSIGNMENT",
    Letter = "LETTER",
    Violation = "VIOLATION",
    PayrollRun = "PAYROLL_RUN",
    EosSettlement = "EOS_SETTLEMENT",
    IdentityDocument = "IDENTITY_DOCUMENT",
    Employee = "EMPLOYEE",
});

impl TaskRecordType {
    /// The state of this record that proves a manual "close on record" task done; `None` = the
    /// record type has no target state (a link only).
    pub const fn manual_proof_state(self) -> Option<&'static str> {
        match self {
            TaskRecordType::Request => Some("APPROVED"),
            TaskRecordType::Loan => Some("DISBURSED"),
            TaskRecordType::CustodyAssignment => Some("ACKNOWLEDGED"),
            TaskRecordType::Letter => Some("ISSUED"),
            TaskRecordType::Violation => Some("DECIDED"),
            TaskRecordType::LeaveRequest
            | TaskRecordType::PayrollRun
            | TaskRecordType::EosSettlement
            | TaskRecordType::IdentityDocument
            | TaskRecordType::Employee => None,
        }
    }
}

/// RECORD = closes only when the linked record reaches `proof_state` (Rule P); CHECKLIST =
/// closes on the last tick; SELF = the assignee marks it done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskProofMode {
    Record,
    Checklist,
    #[serde(rename = "SELF")]
    OwnWord,
}

codes!(TaskProofMode {
    Record = "RECORD",
    Checklist = "CHECKLIST",
    OwnWord = "SELF",
});

/// How a closed task closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskClosure {
    Proven,
    Checklist,
    #[serde(rename = "SELF")]
    OwnWord,
    Unproven,
    Manual,
    SourceCancelled,
    WindowEnded,
}

codes!(TaskClosure {
    Proven = "PROVEN",
    Checklist = "CHECKLIST",
    OwnWord = "SELF",
    Unproven = "UNPROVEN",
    Manual = "MANUAL",
    SourceCancelled = "SOURCE_CANCELLED",
    WindowEnded = "WINDOW_ENDED",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskEventKind {
    Created,
    Assigned,
    Taken,
    Reassigned,
    ReturnedToPool,
    Started,
    Waiting,
    Done,
    Reopened,
    Cancelled,
    ClosedUnproven,
    ProofReceived,
    DueChanged,
    Edited,
    ChecklistTicked,
    ChecklistUnticked,
    ChecklistChanged,
    ReminderSent,
    Escalated,
    SeriesStopped,
}

codes!(TaskEventKind {
    Created = "CREATED",
    Assigned = "ASSIGNED",
    Taken = "TAKEN",
    Reassigned = "REASSIGNED",
    ReturnedToPool = "RETURNED_TO_POOL",
    Started = "STARTED",
    Waiting = "WAITING",
    Done = "DONE",
    Reopened = "REOPENED",
    Cancelled = "CANCELLED",
    ClosedUnproven = "CLOSED_UNPROVEN",
    ProofReceived = "PROOF_RECEIVED",
    DueChanged = "DUE_CHANGED",
    Edited = "EDITED",
    ChecklistTicked = "CHECKLIST_TICKED",
    ChecklistUnticked = "CHECKLIST_UNTICKED",
    ChecklistChanged = "CHECKLIST_CHANGED",
    ReminderSent = "REMINDER_SENT",
    Escalated = "ESCALATED",
    SeriesStopped = "SERIES_STOPPED",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskRepeatFrequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
    #[serde(rename = "EVERY_N_DAYS")]
    EveryNDays,
}

codes!(TaskRepeatFrequency {
    Daily = "DAILY",
    Weekly = "WEEKLY",
    Monthly = "MONTHLY",
    Yearly = "YEARLY",
    EveryNDays = "EVERY_N_DAYS",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskRepeatEnd {
    Never,
    AfterCount,
    OnDate,
}

codes!(TaskRepeatEnd {
    Never = "NEVER",
    AfterCount = "AFTER_COUNT",
    OnDate = "ON_DATE",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskBulkAction {
    Reassign,
    ChangeDue,
    Cancel,
}

codes!(TaskBulkAction {
    Reassign = "REASSIGN",
    ChangeDue = "CHANGE_DUE",
    Cancel = "CANCEL",
});

/// Who gets a task made from a template or a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskAssigneeKind {
    Person,
    Role,
    SubjectManager,
    Subject,
    LastApprover,
    /// The person who sent the request (T-0199).
    Requester,
}

codes!(TaskAssigneeKind {
    Person = "PERSON",
    Role = "ROLE",
    SubjectManager = "SUBJECT_MANAGER",
    Subject = "SUBJECT",
    LastApprover = "LAST_APPROVER",
    Requester = "REQUESTER",
});

/// The group a task of the company is listed under (T-0209).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CompanyTaskModule {
    General,
    Leave,
    Attendance,
    Payroll,
    Loans,
    Expenses,
    Trips,
    Tickets,
    Visas,
    Letters,
    Custody,
    Discipline,
    Insurance,
    Offboarding,
}

codes!(CompanyTaskModule {
    General = "GENERAL",
    Leave = "LEAVE",
    Attendance = "ATTENDANCE",
    Payroll = "PAYROLL",
    Loans = "LOANS",
    Expenses = "EXPENSES",
    Trips = "TRIPS",
    Tickets = "TICKETS",
    Visas = "VISAS",
    Letters = "LETTERS",
    Custody = "CUSTODY",
    Discipline = "DISCIPLINE",
    Insurance = "INSURANCE",
    Offboarding = "OFFBOARDING",
});

/// AFTER_EVENT = N days after the event; EVENT_DATE = the record's own date ± N days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskDueKind {
    AfterEvent,
    EventDate,
}

codes!(TaskDueKind {
    AfterEvent = "AFTER_EVENT",
    EventDate = "EVENT_DATE",
});

/// The list tabs. RECEIVED = the closed tasks whose result was sent to the caller (T-0199).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskView {
    Mine,
    Given,
    All,
    Received,
}

codes!(TaskView {
    Mine = "MINE",
    Given = "GIVEN",
    All = "ALL",
    Received = "RECEIVED",
});

/// The due filter of the list (company timezone).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskDueFilter {
    Overdue,
    Today,
    ThisWeek,
    #[serde(rename = "NONE")]
    NoDate,
}

codes!(TaskDueFilter {
    Overdue = "OVERDUE",
    Today = "TODAY",
    ThisWeek = "THIS_WEEK",
    NoDate = "NONE",
});

/// A person of this company (a membership) and, when linked, his employee record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskMember {
    pub membership_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
}

/// Whom the caller may give a task to (D6): people (himself, his direct manager, his team, and with
/// `tasks.task.create_any` everyone it covers) and, when he may use pools, the company roles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskAssigneeOptions {
    pub people: Vec<TaskMember>,
    pub roles: Vec<TaskRoleRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRoleRef {
    pub id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRuleRef {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskRecordLink {
    #[serde(rename = "type")]
    pub record_type: TaskRecordType,
    pub id: Uuid,
}

/// One key fact of the linked record; exactly one value is set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRecordFact {
    pub code: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub text: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub money: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub date: Option<CivilDate>,
}

impl TaskRecordFact {
    pub fn text(code: &str, value: impl Into<String>) -> Self {
        TaskRecordFact {
            code: code.to_owned(),
            text: Some(value.into()),
            money: None,
            date: None,
        }
    }

    pub fn money(code: &str, value: Money) -> Self {
        TaskRecordFact {
            code: code.to_owned(),
            text: None,
            money: Some(value),
            date: None,
        }
    }

    pub fn date(code: &str, value: CivilDate) -> Self {
        TaskRecordFact {
            code: code.to_owned(),
            text: None,
            money: None,
            date: Some(value),
        }
    }
}

/// The linked record as the caller may see it (D3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRecordSummary {
    #[serde(rename = "type")]
    pub record_type: TaskRecordType,
    pub id: Uuid,
    pub access: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub state: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub number: Option<String>,
    pub facts: Vec<TaskRecordFact>,
    /// Only with `access` false, for whoever does a task that a rule made for this request: what it is
    /// about, in words, without pay, medical or personal details (T-0230). Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<TaskRecordBrief>,
}

/// What a request is about, for somebody who may not open it: show it as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRecordBrief {
    /// The kind of request.
    pub title_ar: String,
    pub title_en: String,
    pub lines: Vec<TaskRecordLine>,
}

/// One detail of it, label and value in both languages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRecordLine {
    pub label_ar: String,
    pub label_en: String,
    pub value_ar: String,
    pub value_en: String,
}

impl TaskRecordSummary {
    /// The record exists for the task but the caller may not read it: no facts (D3).
    pub fn no_access(link: TaskRecordLink) -> Self {
        TaskRecordSummary {
            record_type: link.record_type,
            id: link.id,
            access: false,
            state: None,
            number: None,
            facts: Vec::new(),
            brief: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskChecklistItem {
    pub id: Uuid,
    pub position: i32,
    pub text: String,
    pub done: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub done_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub done_by: Option<TaskMember>,
}

/// What the caller may do with the task now (the server checks again on every action).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskActions {
    pub take: bool,
    pub start: bool,
    pub done: bool,
    pub wait: bool,
    pub reopen: bool,
    pub reassign: bool,
    pub remind: bool,
    pub edit: bool,
    pub close_unproven: bool,
    pub cancel: bool,
    pub stop_repeat: bool,
    pub comment: bool,
}

/// A task row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskListItem {
    pub id: Uuid,
    pub number: String,
    pub title: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub title_key: Option<String>,
    pub state: TaskState,
    pub priority: TaskPriority,
    pub source: TaskSource,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub record: Option<TaskRecordLink>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub subject: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee: Option<TaskMember>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pool_role: Option<TaskRoleRef>,
    pub in_pool: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overdue_days: Option<i32>,
    pub due_soon: bool,
    pub proof_mode: TaskProofMode,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub proof_state: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_as: Option<TaskClosure>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waiting_reason: Option<String>,
    pub checklist_total: i32,
    pub checklist_done: i32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub series_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub version: i32,
    /// Closing this task asks for a result (T-0199); absent = no.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub asks_result: bool,
    /// A row of the view RECEIVED: only what a person who is told the result sees; absent = no.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub result_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskPage {
    pub items: Vec<TaskListItem>,
    pub page: PageInfo,
}

/// One task with its checklist, linked record and the caller's actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Task {
    pub id: Uuid,
    pub number: String,
    pub title: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub title_key: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub details: Option<String>,
    pub state: TaskState,
    pub priority: TaskPriority,
    pub source: TaskSource,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub record: Option<TaskRecordLink>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub record_summary: Option<TaskRecordSummary>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub subject: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requester: Option<TaskMember>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub creator: Option<TaskMember>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub rule: Option<TaskRuleRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub template_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub series_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee: Option<TaskMember>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pool_role: Option<TaskRoleRef>,
    pub in_pool: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overdue_days: Option<i32>,
    pub due_soon: bool,
    pub proof_mode: TaskProofMode,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub proof_state: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_as: Option<TaskClosure>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_by: Option<TaskMember>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub close_reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waiting_reason: Option<String>,
    pub reassign_allowed: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_reminded_at: Option<Timestamp>,
    pub checklist: Vec<TaskChecklistItem>,
    pub checklist_total: i32,
    pub checklist_done: i32,
    pub actions: TaskActions,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub version: i32,
    /// The repeat rule of the task's series (absent for a single task).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<TaskSeries>,
    /// What closing this task asks for (T-0199; absent = nothing).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub result_fields: Vec<FormField>,
    /// The answers by field key; kept as the earlier answer after a reopening.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    pub result: Option<Value>,
    /// The results of the earlier steps that led to this task, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub previous_results: Vec<TaskResult>,
    /// The caller is only told the result: everything else is empty or a fixed value; absent = no.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub result_only: bool,
}

/// The result of an earlier step of the same plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskResult {
    pub task_id: Uuid,
    pub number: String,
    pub title: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_by: Option<TaskMember>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_at: Option<Timestamp>,
    pub result_fields: Vec<FormField>,
    /// The answers by field key.
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub result: Value,
}

/// Open-task counts; `all_*` are null without `tasks.task.read`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskSummary {
    pub mine_open: i64,
    pub mine_overdue: i64,
    pub mine_due_today: i64,
    pub mine_pool: i64,
    pub given_open: i64,
    pub nav_badge: i64,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub all_open: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub all_overdue: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub all_pool: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskRepeatInput {
    pub frequency: TaskRepeatFrequency,
    #[serde(default)]
    pub interval_days: Option<i32>,
    #[serde(default)]
    pub weekdays: Vec<i32>,
    #[serde(default)]
    pub month_day: Option<i32>,
    #[serde(default)]
    pub ends: Option<TaskRepeatEnd>,
    #[serde(default)]
    pub ends_after: Option<i32>,
    #[serde(default)]
    pub ends_on: Option<CivilDate>,
}

/// A manual task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct NewTaskInput {
    pub title: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub assignee_membership_id: Option<Uuid>,
    #[serde(default)]
    pub pool_role_id: Option<Uuid>,
    #[serde(default)]
    pub subject_employee_id: Option<Uuid>,
    #[serde(default)]
    pub record: Option<TaskRecordLink>,
    #[serde(default)]
    pub close_on_record: bool,
    #[serde(default)]
    pub due_on: Option<CivilDate>,
    #[serde(default)]
    pub due_at: Option<Timestamp>,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub checklist: Vec<String>,
    #[serde(default)]
    pub checklist_closes: bool,
    #[serde(default)]
    pub template_id: Option<Uuid>,
    #[serde(default)]
    pub repeat: Option<TaskRepeatInput>,
}

/// The whole editable part of a manual task (absent = null).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskUpdateInput {
    pub version: i32,
    pub title: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub due_on: Option<CivilDate>,
    #[serde(default)]
    pub due_at: Option<Timestamp>,
    pub priority: TaskPriority,
}

/// `reason` where the action needs one; `version` refuses a stale action.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskActionInput {
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub version: Option<i32>,
}

/// Closing a task by hand: `result` = the answers by field key, as `result_fields` of the task asks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskDoneInput {
    /// Accepted for older clients; not used.
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub version: Option<i32>,
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    pub result: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskReassignInput {
    #[serde(default)]
    pub assignee_membership_id: Option<Uuid>,
    #[serde(default)]
    pub pool_role_id: Option<Uuid>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub version: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskChecklistItemInput {
    #[serde(default)]
    pub id: Option<Uuid>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskChecklistInput {
    pub items: Vec<TaskChecklistItemInput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskChecklistTickInput {
    pub done: bool,
}

/// A comment; `body` is null once deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskComment {
    pub id: Uuid,
    pub author: TaskMember,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub body: Option<String>,
    pub mentions: Vec<Uuid>,
    pub created_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub edited_at: Option<Timestamp>,
    pub deleted: bool,
    pub own: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskCommentPage {
    pub items: Vec<TaskComment>,
    pub page: PageInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskCommentInput {
    pub body: String,
    #[serde(default)]
    pub mentions: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskCommentUpdateInput {
    pub body: String,
}

/// One timeline entry (codes, dates or ids in `from_value` / `to_value`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskEvent {
    pub id: Uuid,
    pub kind: TaskEventKind,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actor: Option<TaskMember>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub rule: Option<TaskRuleRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub from_value: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub to_value: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    pub at: Timestamp,
    /// The person / role behind `from_value` / `to_value` when that value is one (taken, reassigned,
    /// returned to the pool); absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_person: Option<TaskMember>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_person: Option<TaskMember>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_role: Option<TaskRoleRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_role: Option<TaskRoleRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskEventPage {
    pub items: Vec<TaskEvent>,
    pub page: PageInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskBulkInput {
    pub ids: Vec<Uuid>,
    pub action: TaskBulkAction,
    #[serde(default)]
    pub assignee_membership_id: Option<Uuid>,
    #[serde(default)]
    pub pool_role_id: Option<Uuid>,
    #[serde(default)]
    pub due_on: Option<CivilDate>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskBulkItem {
    pub id: Uuid,
    pub ok: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskBulkResult {
    pub items: Vec<TaskBulkItem>,
    pub ok_count: i32,
    pub failed_count: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskSeries {
    pub id: Uuid,
    pub frequency: TaskRepeatFrequency,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub interval_days: Option<i32>,
    pub weekdays: Vec<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub month_day: Option<i32>,
    pub ends: TaskRepeatEnd,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ends_after: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ends_on: Option<CivilDate>,
    pub occurrences: i32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_due_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stopped_at: Option<Timestamp>,
}

/// PERSON needs `membership_id`, ROLE needs `role_id`; the other kinds need neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskAssigneeSpec {
    pub kind: TaskAssigneeKind,
    #[serde(default)]
    pub membership_id: Option<Uuid>,
    #[serde(default)]
    pub role_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskTemplate {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    pub title_pattern: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub details: Option<String>,
    pub priority: TaskPriority,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_offset_days: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee: Option<TaskAssigneeSpec>,
    pub checklist: Vec<String>,
    pub seeded: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub archived_at: Option<Timestamp>,
    pub used_by_rules: i64,
    pub used_by_tasks: i64,
    pub updated_at: Timestamp,
    pub version: i32,
    /// What a task of this template asks for when it closes (absent = nothing).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub result_fields: Vec<FormField>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskTemplateList {
    pub items: Vec<TaskTemplate>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskTemplateInput {
    pub name_ar: String,
    pub name_en: String,
    pub title_pattern: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub due_offset_days: Option<i32>,
    #[serde(default)]
    pub assignee: Option<TaskAssigneeSpec>,
    #[serde(default)]
    pub checklist: Vec<String>,
    /// At most 10 fields, not EMPLOYEE.
    #[serde(default)]
    pub result_fields: Vec<FormField>,
    #[serde(default)]
    pub version: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskDueSpec {
    pub kind: TaskDueKind,
    pub days: i32,
}

/// This line opens when the task of an earlier line closes as done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskRuleAfter {
    /// Index in `lines`, from 0; always a line above this one.
    pub line: i32,
}

/// One task of a rule (a plan has several). Without `after` it opens with the event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskRuleLine {
    #[serde(default)]
    pub template_id: Option<Uuid>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub checklist: Vec<String>,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    pub assignee: TaskAssigneeSpec,
    pub due: TaskDueSpec,
    /// Plans (exit clearance): an open task of this line blocks sending the settlement (the gate
    /// itself is card part A3). Default false.
    #[serde(default)]
    pub blocks_settlement: bool,
    /// Plans: create this line only for these termination reason codes (empty = any).
    #[serde(default)]
    pub termination_reasons: Vec<String>,
    /// Plans: create this line only for these contract type codes (empty = any).
    #[serde(default)]
    pub contract_types: Vec<String>,
    #[serde(default)]
    pub after: Option<TaskRuleAfter>,
    /// Must hold when the line's turn comes, else the line is skipped. The approval-chain condition
    /// (`all` / `any` / `{field, op, value}`) on `request.*`, `employee.*` and, with `after`,
    /// `result.*` = the answers of that line's task.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    pub condition: Option<Value>,
    /// What closing the task asks for (empty = the template's). At most 10 fields, not EMPLOYEE.
    #[serde(default)]
    pub result_fields: Vec<FormField>,
    /// Who is told when the task is done and may read its result (at most 10).
    #[serde(default)]
    pub result_to: Vec<TaskAssigneeSpec>,
}

/// Every non-empty part must match (empty = any).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskRuleCondition {
    #[serde(default)]
    pub legal_entity_ids: Vec<Uuid>,
    #[serde(default)]
    pub org_unit_ids: Vec<Uuid>,
    #[serde(default)]
    pub request_type_codes: Vec<String>,
    #[serde(default)]
    pub min_amount: Option<Money>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRule {
    pub id: Uuid,
    pub event_code: String,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub condition: Option<TaskRuleCondition>,
    pub lines: Vec<TaskRuleLine>,
    pub proof_mode: TaskProofMode,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub proof_state: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub escalation_role_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub escalation_days: Option<i32>,
    pub reassign_allowed: bool,
    pub enabled: bool,
    pub seeded: bool,
    pub updated_at: Timestamp,
    pub version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskRuleInput {
    pub event_code: String,
    pub name_ar: String,
    pub name_en: String,
    #[serde(default)]
    pub condition: Option<TaskRuleCondition>,
    pub lines: Vec<TaskRuleLine>,
    #[serde(default)]
    pub escalation_role_id: Option<Uuid>,
    #[serde(default)]
    pub escalation_days: Option<i32>,
    #[serde(default)]
    pub reassign_allowed: Option<bool>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub version: Option<i32>,
}

/// A catalog event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskEventDef {
    pub code: String,
    pub source: TaskSource,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub record_type: Option<TaskRecordType>,
    pub proof_mode: TaskProofMode,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub proof_state: Option<String>,
    pub default_due_days: i32,
    pub available: bool,
    pub title_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRuleList {
    pub items: Vec<TaskRule>,
    pub events: Vec<TaskEventDef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskRuleRunOutcome {
    Matched,
    NotMatched,
}

codes!(TaskRuleRunOutcome {
    Matched = "MATCHED",
    NotMatched = "NOT_MATCHED",
});

/// The part of a rule's condition that did not match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskRuleMismatch {
    Entity,
    OrgUnit,
    Amount,
}

codes!(TaskRuleMismatch {
    Entity = "ENTITY",
    OrgUnit = "ORG_UNIT",
    Amount = "AMOUNT",
});

/// What happened to one line of a plan. WAITING = the task before it is not closed yet; NOT_REACHED =
/// the task before it never opened or was cancelled (both derived, never stored). SUBJECT_NOT_TOLD = the
/// task would go to the person the request is about, or to a role he holds, and he must not know of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskRuleStepOutcome {
    Opened,
    ConditionFalse,
    NoAssignee,
    NoRecord,
    NotSupported,
    SourceCancelled,
    SubjectNotTold,
    Waiting,
    NotReached,
}

codes!(TaskRuleStepOutcome {
    Opened = "OPENED",
    ConditionFalse = "CONDITION_FALSE",
    NoAssignee = "NO_ASSIGNEE",
    NoRecord = "NO_RECORD",
    NotSupported = "NOT_SUPPORTED",
    SourceCancelled = "SOURCE_CANCELLED",
    SubjectNotTold = "SUBJECT_NOT_TOLD",
    Waiting = "WAITING",
    NotReached = "NOT_REACHED",
});

/// ASSIGNEE_FALLBACK = nobody fitted the line, so the HR admin role got the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskRuleStepNote {
    AssigneeFallback,
}

codes!(TaskRuleStepNote {
    AssigneeFallback = "ASSIGNEE_FALLBACK",
});

/// One line of the plan of a run. No answers and no names: those are read on the task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRuleStep {
    /// Index in the plan, from 0.
    pub line: i32,
    /// The line this one comes after.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub after_line: Option<i32>,
    /// The title pattern (placeholders not filled in).
    pub title: String,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>, required = true))]
    pub condition: Option<Value>,
    pub outcome: TaskRuleStepOutcome,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<TaskRuleStepNote>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub task_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub task_number: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub task_state: Option<TaskState>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub at: Option<Timestamp>,
}

/// What one rule did for one event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRuleRun {
    pub id: Uuid,
    pub rule: TaskRuleRef,
    pub event_code: String,
    /// The request the event was about.
    pub source_ref: Uuid,
    pub outcome: TaskRuleRunOutcome,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub mismatch: Option<TaskRuleMismatch>,
    pub steps: Vec<TaskRuleStep>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskRuleRunPage {
    pub items: Vec<TaskRuleRun>,
    pub page: PageInfo,
}

/// How far the tasks of an approved request are: two numbers and nothing else (T-0199 D8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskProgress {
    /// The opened tasks that are done.
    pub done: i64,
    /// The tasks the rules have opened so far (a later step counts once it opens). 0 = none.
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskSourceAverage {
    pub source: TaskSource,
    pub closed: i64,
    pub average_hours: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskUnprovenRow {
    pub task_id: Uuid,
    pub number: String,
    pub title: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_by: Option<TaskMember>,
    pub closed_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskReport {
    pub from: CivilDate,
    pub to: CivilDate,
    pub created: i64,
    pub done_on_time: i64,
    pub done_late: i64,
    pub open_overdue: i64,
    pub closed_unproven: i64,
    pub by_source: Vec<TaskSourceAverage>,
    pub unproven: Vec<TaskUnprovenRow>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every code: stored value == wire value, and it reads back (the contract lists these codes).
    macro_rules! assert_codes {
        ($($name:ident),+) => {$(
            for value in $name::ALL {
                assert_eq!($name::from_db(value.db_value()), Some(*value));
                assert_eq!(
                    serde_json::to_value(value).unwrap(),
                    serde_json::Value::String(value.db_value().to_owned()),
                    "{}",
                    stringify!($name)
                );
                let back: $name = serde_json::from_value(serde_json::to_value(value).unwrap()).unwrap();
                assert_eq!(back, *value);
            }
        )+};
    }

    #[test]
    fn codes_round_trip_and_match_the_wire() {
        assert_codes!(
            TaskState,
            TaskPriority,
            TaskSource,
            TaskRecordType,
            TaskProofMode,
            TaskClosure,
            TaskEventKind,
            TaskRepeatFrequency,
            TaskRepeatEnd,
            TaskBulkAction,
            TaskAssigneeKind,
            CompanyTaskModule,
            TaskDueKind,
            TaskView,
            TaskDueFilter,
            TaskRuleRunOutcome,
            TaskRuleMismatch,
            TaskRuleStepOutcome,
            TaskRuleStepNote
        );
        assert_eq!(TaskDueFilter::NoDate.db_value(), "NONE");
        assert_eq!(TaskRepeatFrequency::EveryNDays.db_value(), "EVERY_N_DAYS");
        assert_eq!(TaskProofMode::OwnWord.db_value(), "SELF");
        assert_eq!(
            TaskClosure::from_db("UNPROVEN"),
            Some(TaskClosure::Unproven)
        );
        assert_eq!(TaskSource::from_db("OTHER"), None);
        assert_eq!(OPEN_STATES.len(), 3);
        assert!(
            OPEN_STATES
                .iter()
                .all(|s| TaskState::from_db(s).is_some_and(TaskState::is_open))
        );
    }

    #[test]
    fn a_record_link_reads_its_type_field() {
        let link: TaskRecordLink =
            serde_json::from_value(serde_json::json!({"type": "LOAN", "id": Uuid::nil()})).unwrap();
        assert_eq!(link.record_type, TaskRecordType::Loan);
        assert!(
            serde_json::from_value::<TaskRecordLink>(serde_json::json!({"type": "LOAN"})).is_err()
        );
    }
}
