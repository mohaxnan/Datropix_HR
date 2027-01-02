//! What a notification says, as codes: its [`NotificationKind`], the [`EntityType`] of the record it
//! points to and the closed [`NotificationParams`]. Stable English codes (ADR-0005); the UI renders
//! the sentence. Params hold codes, dates, small integers and ids only — a free-text field does not
//! exist, so a name, an amount, an IBAN or a document number cannot enter a notification.

use kernel::CivilDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NotificationKind {
    /// An approval request waits for your decision.
    ApprovalWaiting,
    /// Your request (or a request about you) was approved.
    RequestApproved,
    /// Your request (or a request about you) was rejected.
    RequestRejected,
    /// Your HR letter was issued.
    LetterReady,
    /// Your payslip is available (the payroll run was locked).
    PayslipAvailable,
    /// An asset was handed over to you.
    CustodyAssigned,
    /// A violation about you was decided.
    ViolationDecided,
    /// An employee's bank account (IBAN) changed; the value is never sent.
    BankAccountChanged,
    /// An identity document expires (daily scan).
    DocumentExpiring,
    /// A fixed-term contract ends (daily scan).
    ContractEnding,
    /// A probation period ends (daily scan).
    ProbationEnding,
    /// A custody handover is still not acknowledged (daily scan).
    CustodyUnacknowledged,
    /// An approval request waits too long (daily scan).
    ApprovalPendingLong,
    /// A violation was recorded about you: submit your statement by `due_date` (T-0142).
    ViolationRecorded,
    /// An employee objected to a penalty: answer by `due_date` (T-0142).
    ObjectionSubmitted,
    /// Your objection was decided (`decision` = ACCEPTED / AMENDED / REJECTED, T-0142).
    ObjectionDecided,
    /// An objection passed its answer deadline `due_date` unanswered (daily scan, T-0142).
    ObjectionUnanswered,
    /// HR has still to tell an employee of a violation and nobody has the task, because only he himself would get it: tell him by
    /// `due_date` (to whoever may record violations about him, never himself, T-0327).
    ViolationNotTold,
    /// Your schedule changed: a roster was published (T-0144; `due_date` = the first changed date).
    SchedulePublished,
    /// A task was assigned to you (or to a pool of a role you hold; T-0148).
    TaskAssigned,
    /// A task of yours is due soon.
    TaskDueSoon,
    /// A task of yours is due today.
    TaskDueToday,
    /// A task of yours is overdue (`pending_days` = days overdue).
    TaskOverdue,
    /// A task you follow is overdue past the escalation threshold.
    TaskEscalated,
    /// Someone reminded you of a task.
    TaskReminder,
    /// You were mentioned in a task comment (never the text).
    TaskMention,
    /// A task you assigned is done.
    TaskDone,
    /// A task of yours was given to someone else.
    TaskReassigned,
    /// A task of yours was cancelled.
    TaskCancelled,
    /// The payment of your loan was recorded (T-0154).
    LoanDisbursed,
    /// Your loan was paid out after its first month, so the schedule moved (`period` = new first
    /// month, T-0154).
    LoanShifted,
    /// A loan instalment due this month waits for a later month (Art. 93 cap; `period`, T-0154).
    LoanCarried,
    /// Your loan is fully repaid (T-0154).
    LoanCompleted,
    /// What was left of your loan was forgiven (`decision` = CLOSED, in place of LOAN_COMPLETED; PART while a payroll run still
    /// deducts some, T-0279 S4).
    LoanForgiven,
    /// Your loan change request was decided (`decision` = APPLIED / APPROVED / NOT_APPLIED /
    /// REJECTED, T-0154).
    LoanChangeDecided,
    /// Your loans would take more of your wage than the limit: say whether you agree (T-0228).
    LoanConsentAsked,
    /// The employee answered about a loan you requested for him (`decision` = AGREED / REFUSED, T-0228).
    LoanConsentAnswered,
    /// The month ended and days of yours still need something (`period` = the attendance month;
    /// daily scan, T-0149).
    AttendanceOpenDays,
    /// Your attendance month was confirmed (`period`, T-0149).
    AttendanceConfirmed,
    /// A day of yours that changed after the confirmation is in a later salary (`period` = the attendance
    /// month). Sent when the pay run that takes it is locked (T-0149).
    AttendanceDifferenceAdded,
    /// HR took back an approved leave of yours (`due_date` = its first day, T-0221).
    LeaveCancelled,
    /// HR's change of an approved leave of yours was approved (`state` = EXTEND, `due_date` = its new last day; EARLY_RETURN or
    /// CONFIRM_RETURN, `due_date` = the first day back at work, T-0153).
    LeaveChanged,
    /// An approved change of a leave was not applied, the leave stands as it was (`state` = PAYROLL_LOCKED / LEAVE_CHANGED,
    /// `due_date` = its first day, T-0153).
    LeaveChangeNotApplied,
    /// A request still waits for your decision: somebody reminded you, or its time limit is near
    /// (`due_date` = the limit, `pending_days` = days since it was sent, T-0206).
    ApprovalReminder,
    /// A step that waited for you was given to somebody else or decided in your place (`decision` =
    /// HANDED_OVER / APPROVED / REJECTED / RETURNED, with `actor` and `given_to`; the reason stands on
    /// the request, T-0206).
    ApprovalStepTaken,
    /// An employee reported a problem with a custody hand-over (never his text, T-0154).
    CustodyDisputed,
    /// A custody request waits for the hand-over or the collection (`due_date` = the day wanted,
    /// T-0154).
    CustodyRequestWaiting,
    /// An item you hold is expected back on `due_date` (daily scan, T-0154).
    CustodyReturnDue,
    /// An item was expected back on `due_date` and is still with the employee (daily scan, T-0154).
    CustodyReturnOverdue,
    /// You were charged for a damaged or lost item: your time to object starts when you open the case (T-0154).
    CustodyCharged,
    /// An employee objected to a charge for a custody item (never his text, T-0154).
    CustodyChargeObjected,
    /// Your objection was answered or the charge was waived (`decision` = ACCEPTED / REDUCED /
    /// REJECTED / WAIVED, T-0154).
    CustodyChargeDecided,
    /// HR closed your approved custody request (`due_date` = the day wanted; the reason stands on the
    /// request, T-0154).
    CustodyRequestClosed,
    /// HR took back an approved short absence of yours (`due_date` = its day, T-0207).
    ShortAbsenceWithdrawn,
    /// HR took back an approved overtime request of yours (`due_date` = its day, T-0207).
    OvertimeRequestWithdrawn,
    /// HR cancelled an approved business trip of yours (`due_date` = its first day, T-0270).
    BusinessTripWithdrawn,
    /// HR cancelled an approved ticket request of yours (`period` = its year, T-0297).
    FlightTicketWithdrawn,
    /// A request of yours that waited was closed because the shift of its day was removed or replaced in the
    /// roster (T-0262 S3; `request_type_code` = `overtime_request` / `short_absence`, `due_date` = its day).
    RequestClosedShiftRemoved,
    /// Your salary of `period` was recorded as paid: say whether it arrived (T-0150).
    SalaryPaid,
    /// You have not said yet whether that salary arrived (daily scan, once, T-0150).
    SalaryReceiptReminder,
    /// An employee says that his salary of `period` did not arrive (never his text, T-0150).
    SalaryNotReceived,
    /// HR recorded that you signed for your salary of `period`: say so when it did not arrive (T-0150).
    SalarySheetRecorded,
    /// The payment record of your salary of `period` was withdrawn (T-0150).
    SalaryRecordUndone,
    /// An unpaid salary of `period` could not go with the next one, because the employee is not in that run: it is
    /// due in its own month again. To everybody who can record payments (T-0150).
    SalaryCarryFailed,
    /// The company's notice e-mails are not getting out (T-0173 E10), to the holders of
    /// `alerts.email.manage`, at most once per state and Saudi day: `state` = AUTH_FAILED (the server refused the
    /// sign-in, sending is paused) or FAILING (recent mails failed). In-app only, never mailed.
    EmailDeliveryFailing,
    /// A reminder to check in or out around your shift of `due_date` (T-0265): `state` = BEFORE_START (the shift
    /// starts soon), BEFORE_LATE (the late grace ends soon and you have not checked in), BEFORE_END (the shift ends
    /// soon) or AFTER_END (the shift ended and you have not checked out). In-app only.
    PunchReminder,
    /// Payroll waits for the monthly attendance sheet of `legal_entity_id` and `period` (T-0278): to whoever can
    /// confirm it, at most once per Saudi day. A sheet its approval chain reviews: APPROVAL_REMINDER instead.
    AttendanceSheetReminder,
    /// The last days of a leaver wait for your confirmation before his settlement (T-0290): open the attendance sheet of the settlement
    /// (`entity_id`). To whoever can confirm it, or to the one it was handed to.
    SettlementSheetWaiting,
    /// A colleague tells you that the pay of `employee` changes from `due_date` on (T-0280): never the amount, the reason or the paper,
    /// which open with your own rights. `state` = OWN: it is your own pay. In-app only, once per change.
    SalaryChanged,
}

impl NotificationKind {
    pub const ALL: [NotificationKind; 69] = [
        NotificationKind::ApprovalWaiting,
        NotificationKind::RequestApproved,
        NotificationKind::RequestRejected,
        NotificationKind::LetterReady,
        NotificationKind::PayslipAvailable,
        NotificationKind::CustodyAssigned,
        NotificationKind::ViolationDecided,
        NotificationKind::BankAccountChanged,
        NotificationKind::DocumentExpiring,
        NotificationKind::ContractEnding,
        NotificationKind::ProbationEnding,
        NotificationKind::CustodyUnacknowledged,
        NotificationKind::ApprovalPendingLong,
        NotificationKind::ViolationRecorded,
        NotificationKind::ObjectionSubmitted,
        NotificationKind::ObjectionDecided,
        NotificationKind::ObjectionUnanswered,
        NotificationKind::ViolationNotTold,
        NotificationKind::SchedulePublished,
        NotificationKind::TaskAssigned,
        NotificationKind::TaskDueSoon,
        NotificationKind::TaskDueToday,
        NotificationKind::TaskOverdue,
        NotificationKind::TaskEscalated,
        NotificationKind::TaskReminder,
        NotificationKind::TaskMention,
        NotificationKind::TaskDone,
        NotificationKind::TaskReassigned,
        NotificationKind::TaskCancelled,
        NotificationKind::LoanDisbursed,
        NotificationKind::LoanShifted,
        NotificationKind::LoanCarried,
        NotificationKind::LoanCompleted,
        NotificationKind::LoanForgiven,
        NotificationKind::LoanChangeDecided,
        NotificationKind::LoanConsentAsked,
        NotificationKind::LoanConsentAnswered,
        NotificationKind::AttendanceOpenDays,
        NotificationKind::AttendanceConfirmed,
        NotificationKind::AttendanceDifferenceAdded,
        NotificationKind::LeaveCancelled,
        NotificationKind::LeaveChanged,
        NotificationKind::LeaveChangeNotApplied,
        NotificationKind::ApprovalReminder,
        NotificationKind::ApprovalStepTaken,
        NotificationKind::CustodyDisputed,
        NotificationKind::CustodyRequestWaiting,
        NotificationKind::CustodyReturnDue,
        NotificationKind::CustodyReturnOverdue,
        NotificationKind::CustodyCharged,
        NotificationKind::CustodyChargeObjected,
        NotificationKind::CustodyChargeDecided,
        NotificationKind::CustodyRequestClosed,
        NotificationKind::ShortAbsenceWithdrawn,
        NotificationKind::OvertimeRequestWithdrawn,
        NotificationKind::BusinessTripWithdrawn,
        NotificationKind::FlightTicketWithdrawn,
        NotificationKind::RequestClosedShiftRemoved,
        NotificationKind::SalaryPaid,
        NotificationKind::SalaryReceiptReminder,
        NotificationKind::SalaryNotReceived,
        NotificationKind::SalarySheetRecorded,
        NotificationKind::SalaryRecordUndone,
        NotificationKind::SalaryCarryFailed,
        NotificationKind::EmailDeliveryFailing,
        NotificationKind::PunchReminder,
        NotificationKind::AttendanceSheetReminder,
        NotificationKind::SettlementSheetWaiting,
        NotificationKind::SalaryChanged,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            NotificationKind::ApprovalWaiting => "APPROVAL_WAITING",
            NotificationKind::RequestApproved => "REQUEST_APPROVED",
            NotificationKind::RequestRejected => "REQUEST_REJECTED",
            NotificationKind::LetterReady => "LETTER_READY",
            NotificationKind::PayslipAvailable => "PAYSLIP_AVAILABLE",
            NotificationKind::CustodyAssigned => "CUSTODY_ASSIGNED",
            NotificationKind::ViolationDecided => "VIOLATION_DECIDED",
            NotificationKind::BankAccountChanged => "BANK_ACCOUNT_CHANGED",
            NotificationKind::DocumentExpiring => "DOCUMENT_EXPIRING",
            NotificationKind::ContractEnding => "CONTRACT_ENDING",
            NotificationKind::ProbationEnding => "PROBATION_ENDING",
            NotificationKind::CustodyUnacknowledged => "CUSTODY_UNACKNOWLEDGED",
            NotificationKind::ApprovalPendingLong => "APPROVAL_PENDING_LONG",
            NotificationKind::ViolationRecorded => "VIOLATION_RECORDED",
            NotificationKind::ObjectionSubmitted => "OBJECTION_SUBMITTED",
            NotificationKind::ObjectionDecided => "OBJECTION_DECIDED",
            NotificationKind::ObjectionUnanswered => "OBJECTION_UNANSWERED",
            NotificationKind::ViolationNotTold => "VIOLATION_NOT_TOLD",
            NotificationKind::SchedulePublished => "SCHEDULE_PUBLISHED",
            NotificationKind::TaskAssigned => "TASK_ASSIGNED",
            NotificationKind::TaskDueSoon => "TASK_DUE_SOON",
            NotificationKind::TaskDueToday => "TASK_DUE_TODAY",
            NotificationKind::TaskOverdue => "TASK_OVERDUE",
            NotificationKind::TaskEscalated => "TASK_ESCALATED",
            NotificationKind::TaskReminder => "TASK_REMINDER",
            NotificationKind::TaskMention => "TASK_MENTION",
            NotificationKind::TaskDone => "TASK_DONE",
            NotificationKind::TaskReassigned => "TASK_REASSIGNED",
            NotificationKind::TaskCancelled => "TASK_CANCELLED",
            NotificationKind::LoanDisbursed => "LOAN_DISBURSED",
            NotificationKind::LoanShifted => "LOAN_SHIFTED",
            NotificationKind::LoanCarried => "LOAN_CARRIED",
            NotificationKind::LoanCompleted => "LOAN_COMPLETED",
            NotificationKind::LoanForgiven => "LOAN_FORGIVEN",
            NotificationKind::LoanChangeDecided => "LOAN_CHANGE_DECIDED",
            NotificationKind::LoanConsentAsked => "LOAN_CONSENT_ASKED",
            NotificationKind::LoanConsentAnswered => "LOAN_CONSENT_ANSWERED",
            NotificationKind::AttendanceOpenDays => "ATTENDANCE_OPEN_DAYS",
            NotificationKind::AttendanceConfirmed => "ATTENDANCE_CONFIRMED",
            NotificationKind::AttendanceDifferenceAdded => "ATTENDANCE_DIFFERENCE_ADDED",
            NotificationKind::LeaveCancelled => "LEAVE_CANCELLED",
            NotificationKind::LeaveChanged => "LEAVE_CHANGED",
            NotificationKind::LeaveChangeNotApplied => "LEAVE_CHANGE_NOT_APPLIED",
            NotificationKind::ApprovalReminder => "APPROVAL_REMINDER",
            NotificationKind::ApprovalStepTaken => "APPROVAL_STEP_TAKEN",
            NotificationKind::CustodyDisputed => "CUSTODY_DISPUTED",
            NotificationKind::CustodyRequestWaiting => "CUSTODY_REQUEST_WAITING",
            NotificationKind::CustodyReturnDue => "CUSTODY_RETURN_DUE",
            NotificationKind::CustodyReturnOverdue => "CUSTODY_RETURN_OVERDUE",
            NotificationKind::CustodyCharged => "CUSTODY_CHARGED",
            NotificationKind::CustodyChargeObjected => "CUSTODY_CHARGE_OBJECTED",
            NotificationKind::CustodyChargeDecided => "CUSTODY_CHARGE_DECIDED",
            NotificationKind::CustodyRequestClosed => "CUSTODY_REQUEST_CLOSED",
            NotificationKind::ShortAbsenceWithdrawn => "SHORT_ABSENCE_WITHDRAWN",
            NotificationKind::OvertimeRequestWithdrawn => "OVERTIME_REQUEST_WITHDRAWN",
            NotificationKind::BusinessTripWithdrawn => "BUSINESS_TRIP_WITHDRAWN",
            NotificationKind::FlightTicketWithdrawn => "FLIGHT_TICKET_WITHDRAWN",
            NotificationKind::RequestClosedShiftRemoved => "REQUEST_CLOSED_SHIFT_REMOVED",
            NotificationKind::SalaryPaid => "SALARY_PAID",
            NotificationKind::SalaryReceiptReminder => "SALARY_RECEIPT_REMINDER",
            NotificationKind::SalaryNotReceived => "SALARY_NOT_RECEIVED",
            NotificationKind::SalarySheetRecorded => "SALARY_SHEET_RECORDED",
            NotificationKind::SalaryRecordUndone => "SALARY_RECORD_UNDONE",
            NotificationKind::SalaryCarryFailed => "SALARY_CARRY_FAILED",
            NotificationKind::EmailDeliveryFailing => "EMAIL_DELIVERY_FAILING",
            NotificationKind::PunchReminder => "PUNCH_REMINDER",
            NotificationKind::AttendanceSheetReminder => "ATTENDANCE_SHEET_REMINDER",
            NotificationKind::SettlementSheetWaiting => "SETTLEMENT_SHEET_WAITING",
            NotificationKind::SalaryChanged => "SALARY_CHANGED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.db_value() == value)
    }
}

/// The kind of record a notification points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = NotificationEntityType))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntityType {
    ApprovalRequest,
    HrLetter,
    Payslip,
    CustodyAssignment,
    Violation,
    Employee,
    IdentityDocument,
    Contract,
    /// A roster publish batch (T-0144).
    Schedule,
    /// A task (T-0148).
    Task,
    /// A loan or salary advance (T-0154).
    Loan,
    /// A monthly attendance sheet; the employee opens his own month (`period`, T-0149).
    AttendanceSheet,
    /// A leave request (T-0221).
    LeaveRequest,
    /// An employee's custody request (T-0154).
    CustodyRequest,
    /// A damaged, lost or incomplete custody item and its charge (T-0154).
    CustodyDamageCase,
    /// The company's e-mail sending (`entity_id` = the company; the UI opens the e-mail log, T-0173).
    EmailSending,
    /// An end-of-service settlement (T-0290).
    Settlement,
}

impl EntityType {
    pub const ALL: [EntityType; 17] = [
        EntityType::ApprovalRequest,
        EntityType::HrLetter,
        EntityType::Payslip,
        EntityType::CustodyAssignment,
        EntityType::Violation,
        EntityType::Employee,
        EntityType::IdentityDocument,
        EntityType::Contract,
        EntityType::Schedule,
        EntityType::Task,
        EntityType::Loan,
        EntityType::AttendanceSheet,
        EntityType::LeaveRequest,
        EntityType::CustodyRequest,
        EntityType::CustodyDamageCase,
        EntityType::EmailSending,
        EntityType::Settlement,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            EntityType::ApprovalRequest => "APPROVAL_REQUEST",
            EntityType::HrLetter => "HR_LETTER",
            EntityType::Payslip => "PAYSLIP",
            EntityType::CustodyAssignment => "CUSTODY_ASSIGNMENT",
            EntityType::Violation => "VIOLATION",
            EntityType::Employee => "EMPLOYEE",
            EntityType::IdentityDocument => "IDENTITY_DOCUMENT",
            EntityType::Contract => "CONTRACT",
            EntityType::Schedule => "SCHEDULE",
            EntityType::Task => "TASK",
            EntityType::Loan => "LOAN",
            EntityType::AttendanceSheet => "ATTENDANCE_SHEET",
            EntityType::LeaveRequest => "LEAVE_REQUEST",
            EntityType::CustodyRequest => "CUSTODY_REQUEST",
            EntityType::CustodyDamageCase => "CUSTODY_DAMAGE_CASE",
            EntityType::EmailSending => "EMAIL_SENDING",
            EntityType::Settlement => "SETTLEMENT",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.db_value() == value)
    }
}

/// The few values the UI needs to write the sentence; null when they do not apply to the kind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NotificationParams {
    /// APPROVAL_* / REQUEST_*: the request type code.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub request_type_code: Option<String>,
    /// VIOLATION_DECIDED: APPROVED (the penalty stands) or REJECTED; OBJECTION_DECIDED: ACCEPTED /
    /// AMENDED / REJECTED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision: Option<String>,
    /// DOCUMENT_EXPIRING: the document type code (`IQAMA`, `PASSPORT`, …).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub document_type: Option<String>,
    /// LETTER_READY: the letter type code.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub letter_type: Option<String>,
    /// Expiry / contract end / probation end date; CUSTODY_*: the date the asset was handed over,
    /// CUSTODY_REQUEST_WAITING / _CLOSED: the day wanted, CUSTODY_RETURN_*: the expected return;
    /// VIOLATION_RECORDED: the last day of the statement window; OBJECTION_*: the answer deadline;
    /// LEAVE_CANCELLED, LEAVE_CHANGE_NOT_APPLIED: the first day of the leave; LEAVE_CHANGED: its new last day or the first day back; APPROVAL_REMINDER: the time limit of the step;
    /// SHORT_ABSENCE_WITHDRAWN: the day of the absence; OVERTIME_REQUEST_WITHDRAWN: the day of the overtime;
    /// SALARY_CHANGED: the first day of the new pay;
    /// BUSINESS_TRIP_WITHDRAWN: the first day of the trip.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_date: Option<CivilDate>,
    /// Scan alerts: the lead-days threshold reached (0 = the date has come).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub threshold_days: Option<i32>,
    /// PAYSLIP_AVAILABLE, SALARY_*, and the approval kinds of a `payroll_run`: the payroll month `YYYY-MM`;
    /// ATTENDANCE_*: the attendance month. FLIGHT_TICKET_WITHDRAWN: the year `YYYY` of the tickets.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub period: Option<String>,
    /// PAYSLIP_AVAILABLE, SALARY_*: the payroll run of the payslip.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_id: Option<Uuid>,
    /// APPROVAL_PENDING_LONG: the days-waiting threshold reached. CUSTODY_UNACKNOWLEDGED: the real
    /// days since the handover when the notification was written (T-0140). APPROVAL_REMINDER: the days
    /// since the request was sent.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pending_days: Option<i32>,
    /// TASK_*: the task number `TSK-YYYY-NNNNNN` (the title is read live, never stored here).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_number: Option<String>,
    /// The approval kinds of a `payroll_run` (T-0191): the legal entity of the run; ATTENDANCE_SHEET_REMINDER: of the sheet; its name is the
    /// notification's `legal_entity`, read live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legal_entity_id: Option<Uuid>,
    /// APPROVAL_STEP_TAKEN: the employee who gave your step away or decided it; his name is the
    /// notification's `actor`, read live (T-0206).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_employee_id: Option<Uuid>,
    /// APPROVAL_STEP_TAKEN: the employee who got the step; his name is the notification's `given_to`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_to_employee_id: Option<Uuid>,
    /// EMAIL_DELIVERY_FAILING: AUTH_FAILED (sending is paused: the server refused the sign-in) or
    /// FAILING (recent mails failed; T-0173 E10). SALARY_SHEET_RECORDED, ATTENDANCE_DIFFERENCE_ADDED: ASK_HR = questions go
    /// to HR, there is no payslip to open; left out = the payslip answers them. SALARY_CHANGED: OWN = it is the reader's own pay.
    /// LEAVE_CHANGED: EXTEND / EARLY_RETURN / CONFIRM_RETURN. LEAVE_CHANGE_NOT_APPLIED: PAYROLL_LOCKED / LEAVE_CHANGED.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// REQUEST_APPROVED: the action of the approval path that sent it (T-0236); its text is the notification's `message`, read live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_no: Option<i32>,
}

impl NotificationParams {
    /// The stored form: only the values that are set (`{}` when none).
    pub fn to_db(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Value::Object(map) = &mut value {
            map.retain(|_, field| !field.is_null());
            value
        } else {
            Value::Object(serde_json::Map::new())
        }
    }

    /// Reads the stored form; anything unexpected reads as no params (never fails a list).
    pub fn from_db(value: Value) -> Self {
        serde_json::from_value(value).unwrap_or_default()
    }

    /// `Err(field)` when a value is not a code / period / bounded number. Guards the closed shape:
    /// codes are ASCII identifiers, so no name or free text fits.
    pub fn check(&self) -> Result<(), &'static str> {
        // A request type code is company-defined (DB pattern `^[a-z][a-z0-9_.]{0,62}$`).
        if self
            .request_type_code
            .as_deref()
            .is_some_and(|code| !is_code(code))
        {
            return Err("request_type_code");
        }
        let enum_codes = [
            ("decision", &self.decision),
            ("document_type", &self.document_type),
            ("letter_type", &self.letter_type),
            ("state", &self.state),
        ];
        for (field, code) in enum_codes {
            if code.as_deref().is_some_and(|code| !is_enum_code(code)) {
                return Err(field);
            }
        }
        if self
            .task_number
            .as_deref()
            .is_some_and(|number| !is_task_number(number))
        {
            return Err("task_number");
        }
        if self
            .period
            .as_deref()
            .is_some_and(|period| !is_period(period) && !is_year(period))
        {
            return Err("period");
        }
        if self
            .threshold_days
            .is_some_and(|days| !(0..=366).contains(&days))
        {
            return Err("threshold_days");
        }
        // T-0140: CUSTODY_UNACKNOWLEDGED carries the real days since the handover (may exceed a year).
        if self
            .pending_days
            .is_some_and(|days| !(0..=36_600).contains(&days))
        {
            return Err("pending_days");
        }
        if self.message_no.is_some_and(|no| !(0..=99).contains(&no)) {
            return Err("message_no");
        }
        Ok(())
    }
}

/// 1–64 ASCII letters, digits, `_`, `.` or `-`, starting with a letter (no spaces: no names).
pub fn is_code(value: &str) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 64
        && bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// An enum code of this system (`IQAMA`, `APPROVED`, …): an [`is_code`] with at most 4 digits, so an
/// IBAN, an identity number or a phone number never passes.
pub fn is_enum_code(value: &str) -> bool {
    is_code(value) && value.bytes().filter(u8::is_ascii_digit).count() <= 4
}

/// `TSK-YYYY-NNNNNN` (T-0148).
fn is_task_number(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 15
        && value.starts_with("TSK-")
        && bytes[8] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, b)| index < 4 || index == 8 || b.is_ascii_digit())
}

/// `YYYY`: what is counted by the year (FLIGHT_TICKET_WITHDRAWN).
fn is_year(value: &str) -> bool {
    value.len() == 4 && value.bytes().all(|b| b.is_ascii_digit())
}

/// `YYYY-MM` with a month 01–12.
pub fn is_period(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, b)| index == 4 || b.is_ascii_digit())
        && value[5..7]
            .parse::<u32>()
            .is_ok_and(|month| (1..=12).contains(&month))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_entities_round_trip() {
        for kind in NotificationKind::ALL {
            assert_eq!(NotificationKind::from_db(kind.db_value()), Some(kind));
            // The wire code equals the stored code.
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                Value::String(kind.db_value().to_owned())
            );
        }
        for entity in EntityType::ALL {
            assert_eq!(EntityType::from_db(entity.db_value()), Some(entity));
            assert_eq!(
                serde_json::to_value(entity).unwrap(),
                Value::String(entity.db_value().to_owned())
            );
        }
        assert_eq!(NotificationKind::from_db("OTHER"), None);
        assert_eq!(EntityType::from_db("OTHER"), None);
    }

    #[test]
    fn params_store_only_set_values_and_read_back() {
        let params = NotificationParams {
            document_type: Some("IQAMA".into()),
            due_date: CivilDate::from_ymd(2027, 1, 5),
            threshold_days: Some(30),
            ..NotificationParams::default()
        };
        let stored = params.to_db();
        assert_eq!(
            stored,
            serde_json::json!({"document_type": "IQAMA", "due_date": "2027-01-05", "threshold_days": 30})
        );
        assert_eq!(NotificationParams::from_db(stored), params);
        assert_eq!(NotificationParams::default().to_db(), serde_json::json!({}));
        // Unexpected stored shapes never fail a list.
        assert_eq!(
            NotificationParams::from_db(serde_json::json!({"note": "x"})),
            NotificationParams::default()
        );
    }

    #[test]
    fn params_reject_free_text() {
        let ok = NotificationParams {
            request_type_code: Some("leave_annual".into()),
            period: Some("2026-12".into()),
            pending_days: Some(3),
            ..NotificationParams::default()
        };
        assert_eq!(ok.check(), Ok(()));
        let name = NotificationParams {
            request_type_code: Some("Ahmed Ali".into()),
            ..NotificationParams::default()
        };
        assert_eq!(name.check(), Err("request_type_code"));
        let iban = NotificationParams {
            document_type: Some("SA0380000000608010167519".into()),
            ..NotificationParams::default()
        };
        // A code has at most 4 digits: an IBAN, an identity or a phone number never fits.
        assert_eq!(iban.check(), Err("document_type"));
        let year = NotificationParams {
            period: Some("2027".into()),
            ..NotificationParams::default()
        };
        assert_eq!(year.check(), Ok(()));
        for period in [
            "2026-13", "2026-1", "202612", "2026-00", "abcd-12", "20261", "abcd",
        ] {
            let bad = NotificationParams {
                period: Some(period.into()),
                ..NotificationParams::default()
            };
            assert_eq!(bad.check(), Err("period"), "{period}");
        }
        let days = NotificationParams {
            threshold_days: Some(400),
            ..NotificationParams::default()
        };
        assert_eq!(days.check(), Err("threshold_days"));
        assert!(is_code("fixture_0123456789"));
        assert!(!is_enum_code("fixture_0123456789"));
        assert!(!is_code(""));
        assert!(!is_code("1abc"));
        assert!(!is_code(&"a".repeat(65)));
    }
}
