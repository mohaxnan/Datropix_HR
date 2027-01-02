//! Requests: submit, decide, cancel, resubmit, the inbox and the history (spec §5, §6, §12; design
//! delta D5, D7, D8). Every transition locks the request row, writes an append-only history row
//! and an audit event in the same transaction; terminal decisions publish their outbox event there.

use std::collections::HashMap;

use access::{Caller, Principal, Subject, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::chain::StepSpec;
use crate::condition::{Facts, validate_facts};
use crate::config::{RequestType, candidate, chains_of, find_type_by_code};
use crate::engine::{self, Assignee, History, Parties, RequestRow, Resolution, request_columns};
use crate::form::{EmployeeScope, FieldType, FormField};
use crate::{
    Approvals, REQUEST_CANCEL_ANY, REQUEST_READ, REQUEST_SUBMIT, REQUEST_SUBMIT_ON_BEHALF,
    conflict, cursor, field_error, query_failed, saudi_date,
};

pub const REQUEST_SUBMITTED: Action = Action::new("approvals.request.submit");
pub const REQUEST_DECIDED: Action = Action::new("approvals.request.decide");
pub const REQUEST_CANCELLED_ACTION: Action = Action::new("approvals.request.cancel");
pub const REQUEST_RESUBMITTED: Action = Action::new("approvals.request.resubmit");
/// A request taken away on paper.
pub const REQUEST_PRINTED: Action = Action::new("approvals.request.print");
const ENTITY_TYPE: &str = "approval_request";
const MAX_COMMENT: usize = 2000;

/// Built-in types whose module corrects its own record after a return and sends it as a NEW request
/// (T-0185, payroll run; T-0244 S6, the review of a monthly attendance sheet): the returned request stays as
/// history and is never resubmitted, so an old approval never waits next to a changed record.
const SENT_AGAIN_AS_NEW: &[&str] = &["payroll_run", "attendance_review"];

/// Built-in types whose request is about a month of a legal entity (a payroll run, a monthly attendance sheet),
/// not about a person: its subject is only the person who sent it (T-0191). Such a request names the month and
/// the legal entity in its facts.
const ABOUT_A_MONTH: &[&str] = &["payroll_run", "attendance_review"];

/// See [`ABOUT_A_MONTH`].
pub fn about_a_month(request_type_code: &str) -> bool {
    ABOUT_A_MONTH.contains(&request_type_code)
}

/// Is a RETURNED request of this type closed for good (see [`SENT_AGAIN_AS_NEW`])?
pub(crate) fn return_is_final(request_type_code: &str) -> bool {
    SENT_AGAIN_AS_NEW.contains(&request_type_code)
}

/// The rule of [`inbox`] on `approval_requests r`: `$1` tenant, `$2` membership, `$3` today
/// (Saudi civil date, for delegation windows), or another parameter for it.
macro_rules! waiting_for_membership {
    () => {
        crate::requests::waiting_for_membership!("$3")
    };
    ($today:literal) => {
        concat!(
        "r.tenant_id = $1 AND r.status = 'IN_APPROVAL' \
         AND r.requester_membership_id <> $2 AND r.subject_membership_id IS DISTINCT FROM $2 \
         AND (r.assignee_membership_id = $2 \
              OR r.assignee_membership_id IN (SELECT d.from_membership_id FROM approval_delegations d \
                   WHERE d.tenant_id = $1 AND d.to_membership_id = $2 AND d.revoked_at IS NULL \
                     AND d.starts_on <= ", $today, " AND d.ends_on >= ", $today, " \
                     AND (d.request_type_id IS NULL OR d.request_type_id = r.request_type_id)) \
              OR r.assignee_role_code IN (SELECT mr.role_code FROM membership_roles mr \
                   WHERE mr.tenant_id = $1 AND mr.membership_id = $2))"
        )
    };
}
pub(crate) use waiting_for_membership;

macro_rules! history_columns {
    () => {
        "id, request_id, round, step, event, actor_membership_id, on_behalf_of_membership_id, \
         to_membership_id, to_role_code, reason, comment, occurred_at"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequestStatus {
    InApproval,
    Approved,
    Rejected,
    /// Sent back to the requester to edit and resubmit.
    Returned,
    Cancelled,
}

impl RequestStatus {
    pub(crate) fn db_value(self) -> &'static str {
        match self {
            RequestStatus::InApproval => "IN_APPROVAL",
            RequestStatus::Approved => "APPROVED",
            RequestStatus::Rejected => "REJECTED",
            RequestStatus::Returned => "RETURNED",
            RequestStatus::Cancelled => "CANCELLED",
        }
    }

    pub(crate) fn from_db(value: &str) -> Self {
        match value {
            "APPROVED" => RequestStatus::Approved,
            "REJECTED" => RequestStatus::Rejected,
            "RETURNED" => RequestStatus::Returned,
            "CANCELLED" => RequestStatus::Cancelled,
            _ => RequestStatus::InApproval,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HistoryEvent {
    Submit,
    Resubmit,
    Approve,
    Reject,
    Return,
    Delegate,
    Skip,
    Escalate,
    Cancel,
    /// The approver of the waiting step was reminded (T-0236): by a person, or by the daily scan (no actor).
    /// Decides nothing and gives its actor no part in the request.
    Remind,
}

impl HistoryEvent {
    pub(crate) fn db_value(self) -> &'static str {
        match self {
            HistoryEvent::Submit => "SUBMIT",
            HistoryEvent::Resubmit => "RESUBMIT",
            HistoryEvent::Approve => "APPROVE",
            HistoryEvent::Reject => "REJECT",
            HistoryEvent::Return => "RETURN",
            HistoryEvent::Delegate => "DELEGATE",
            HistoryEvent::Skip => "SKIP",
            HistoryEvent::Escalate => "ESCALATE",
            HistoryEvent::Cancel => "CANCEL",
            HistoryEvent::Remind => "REMIND",
        }
    }

    pub(crate) fn from_db(value: &str) -> Self {
        match value {
            "SUBMIT" => HistoryEvent::Submit,
            "RESUBMIT" => HistoryEvent::Resubmit,
            "APPROVE" => HistoryEvent::Approve,
            "REJECT" => HistoryEvent::Reject,
            "RETURN" => HistoryEvent::Return,
            "DELEGATE" => HistoryEvent::Delegate,
            "SKIP" => HistoryEvent::Skip,
            "ESCALATE" => HistoryEvent::Escalate,
            "REMIND" => HistoryEvent::Remind,
            _ => HistoryEvent::Cancel,
        }
    }
}

/// In what capacity a history row was written (T-0236), read from the row itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ActedAs {
    /// In his own name.
    #[serde(rename = "SELF")]
    Own,
    /// As the delegate of `on_behalf_of`.
    Delegate,
    /// In the place of an approver who is away, with `approvals.request.act_for` and a reason: he decided
    /// the step or gave it to somebody else.
    InPlace,
    /// Nobody: a rule of the path, a time limit or the daily scan.
    System,
}

impl ActedAs {
    fn of(actor: Option<Uuid>, on_behalf_of: Option<Uuid>, reason: Option<&str>) -> Self {
        if actor.is_none() {
            ActedAs::System
        } else if matches!(
            reason,
            Some(crate::stand_in::IN_PLACE | crate::stand_in::HANDED_OVER)
        ) {
            // Asked first: the approver is `on_behalf_of` here too, but he delegated nothing.
            ActedAs::InPlace
        } else if on_behalf_of.is_some() {
            ActedAs::Delegate
        } else {
            ActedAs::Own
        }
    }
}

/// A step decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Decision {
    Approve,
    Reject,
    /// Back to the requester for changes.
    Return,
}

/// A new request as an owning module submits it (in its own transaction, [`submit_in`]).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmitInput {
    pub request_type_code: String,
    /// The person the request is about; omit for yourself.
    pub subject_ref: Option<Uuid>,
    /// The owning module's record (e.g. a leave request).
    pub entity_ref: Option<Uuid>,
    /// Flat condition facts: text (≤ 200 chars), integers (money in halalas), booleans. No names.
    pub facts: Option<Value>,
}

/// A new request (the API body: [`SubmitInput`] + the form answers of T-0147).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = SubmitInput))]
#[serde(deny_unknown_fields)]
pub struct SubmitRequest {
    pub request_type_code: String,
    /// The person the request is about; omit for yourself.
    #[serde(default)]
    pub subject_ref: Option<Uuid>,
    /// The owning module's record (e.g. a leave request).
    #[serde(default)]
    pub entity_ref: Option<Uuid>,
    /// Flat condition facts: text (≤ 200 chars), integers (money in halalas), booleans. No names.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    #[serde(default)]
    pub facts: Option<Value>,
    /// Form answers by field key (T-0147), validated against the published form version.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    #[serde(default)]
    pub answers: Option<Value>,
}

impl From<&SubmitInput> for SubmitRequest {
    fn from(input: &SubmitInput) -> Self {
        SubmitRequest {
            request_type_code: input.request_type_code.clone(),
            subject_ref: input.subject_ref,
            entity_ref: input.entity_ref,
            facts: input.facts.clone(),
            answers: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct DecisionInput {
    pub decision: Decision,
    /// The request's `activation` the decider saw; a different current value → 409.
    pub activation: i32,
    /// Up to 2000 characters.
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CancelInput {
    /// Up to 2000 characters.
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ResubmitInput {
    /// New facts of a company-defined type; omit to keep the current ones. Ignored for a built-in
    /// type: its facts come from the record (T-0186).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    pub facts: Option<Value>,
    /// Up to 2000 characters.
    pub comment: Option<String>,
    /// Corrected form answers (T-0147), validated against the request's own form version; omit to
    /// keep the current ones.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    #[serde(default)]
    pub answers: Option<Value>,
}

/// A request (summary).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApprovalRequest {
    pub id: Uuid,
    pub request_type_id: Uuid,
    pub request_type_code: String,
    pub requester_membership_id: Uuid,
    pub subject_ref: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub entity_ref: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub facts: Value,
    pub status: RequestStatus,
    pub round: i32,
    pub chain_id: Uuid,
    pub chain_version: i32,
    /// The active step (1-based) while IN_APPROVAL.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current_step: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee_role_code: Option<String>,
    /// Send it back with a decision (stale-decision guard).
    pub activation: i32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub step_due_at: Option<Timestamp>,
    pub submitted_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// The requester's employee record (T-0140); null when he has none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requester: Option<EmployeeRef>,
    /// The employee the request is about; null when the subject is not an employee.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub subject: Option<EmployeeRef>,
    /// The assigned person's employee record; null when a role is assigned or he has none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee: Option<EmployeeRef>,
    /// The form version the request was submitted with (T-0147); null when the type has no form.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub form_version: Option<i32>,
    /// Only on an APPROVED request whose record was taken back afterwards (leave, short absence): since
    /// when it counts no more. The approval itself stays APPROVED. Left out otherwise (T-0230).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_back_at: Option<Timestamp>,
    /// It waits for you and you may not approve it: why, and how it goes on. Only in the list of what waits for you (there the rules
    /// about people alone) and in the request you open (every rule). Left out otherwise (q1092-3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approve_refusal: Option<crate::stand_in::ApproveRefusal>,
    /// It waits for you and is decided on its own page only, never with others (`decideRequests`): why. Only in the list of what
    /// waits for you. Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bulk_refusal: Option<crate::bulk::BulkRefusal>,
    /// How many files are attached to the request itself. 0 in the opened request for the person it is about when somebody
    /// else sent it: its files are withheld from him.
    #[serde(default)]
    pub attachment_count: i64,
}

/// One history row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HistoryEntry {
    pub id: Uuid,
    pub request_id: Uuid,
    pub round: i32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub step: Option<i32>,
    pub event: HistoryEvent,
    /// Null = the system (a timeout).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actor_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub on_behalf_of_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub to_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub to_role_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub comment: Option<String>,
    pub occurred_at: Timestamp,
    /// In his own name, as a delegate, in the approver's place, or the system (T-0236).
    #[serde(default)]
    pub acted_as: ActedAs,
    /// The acting person's employee record (T-0140); null for the system or a user without one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actor: Option<EmployeeRef>,
    /// Whose delegate acted (T-0140). On a row of the system: the person the path chose for the step, who
    /// could not take it (`reason` chosen_person_left or self_actor, T-0236).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub on_behalf_of: Option<EmployeeRef>,
    /// The person the step moved to (T-0140).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub to: Option<EmployeeRef>,
}

/// A request with its steps snapshot and full history (oldest first).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestDetail {
    pub request: ApprovalRequest,
    pub steps: Vec<StepSpec>,
    pub history: Vec<HistoryEntry>,
    /// The form version the request was submitted with; null when the type has no form.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub form_version: Option<i32>,
    /// The form answers by field key (T-0147). Only for the requester, the deciders of this request
    /// and holders of `approvals.request.read` covering the subject; null for anyone else.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>, required = true))]
    pub answers: Option<Value>,
    /// The field definitions of `form_version` (labels in both languages); empty without a form.
    pub form_fields: Vec<FormField>,
    /// Amounts were left out of `request.facts`: the reader is no party to this request and lacks the
    /// right to see pay, loans or penalties (T-0206).
    #[serde(default)]
    pub facts_withheld: bool,
    /// The waiting step is yours to decide now: it waits for you, for somebody whose delegate you are
    /// today, or for a role you hold that covers the subject (T-0206). False for every other reader.
    #[serde(default)]
    pub can_decide: bool,
    /// You may also approve it. False while `can_decide` is true: you may still reject it or send it back, and
    /// `request.approve_refusal` says why you cannot approve it and how it goes on (q1092-3).
    #[serde(default)]
    pub can_approve: bool,
    /// When the approver was last reminded; null = never (T-0206).
    #[serde(default)]
    pub last_reminded_at: Option<Timestamp>,
    /// You may remind him now (`POST …/remind`): you sent the request or `approvals.request.read` covers the
    /// subject, the request waits for somebody else and no reminder went out today.
    #[serde(default)]
    pub can_remind: bool,
    /// Where the one who sent it works today. Null when he has no employee record, and for the person the
    /// request is about when somebody else sent it (T-0298).
    #[serde(default)]
    pub requester_work: Option<crate::org::RequesterWork>,
    /// The step waits for a person or role that is not you, and `approvals.request.act_for` covers the
    /// subject: you may give it to somebody else or decide it in his place (T-0206). The server may still
    /// refuse, with the reason.
    #[serde(default)]
    pub can_act_for: bool,
    /// You may send it back to the requester for changes now: a decision of the waiting step like the others
    /// (T-0236).
    #[serde(default)]
    pub can_return: bool,
    /// You may cancel it now: you sent it and its type lets you, or `approvals.request.cancel_any` covers the
    /// subject; the owning module agrees (T-0236).
    #[serde(default)]
    pub can_cancel: bool,
    /// It came back to you: you may change it and send it again (T-0236).
    #[serde(default)]
    pub can_resubmit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestPage {
    pub items: Vec<ApprovalRequest>,
    pub page: PageInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HistoryPage {
    pub items: Vec<HistoryEntry>,
    pub page: PageInfo,
}

// --- submit ---------------------------------------------------------------------------------------

/// Submit for yourself (`approvals.request.submit`) or for another person in your scope
/// (`approvals.request.submit_on_behalf`). Checks the audience, the submit limit and the answers of
/// the published form (T-0147); selects the chain, snapshots its steps, activates step 1.
///
/// Company-defined types only (T-0188): a built-in request starts from its module, which writes its
/// record with it ([`submit_in`]); here it answers 400 `request_type_code` STARTS_IN_MODULE.
pub async fn submit(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: impl Into<SubmitRequest>,
) -> Result<ApprovalRequest, AppError> {
    let input = input.into();
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let mut created = submit_core(engine, &mut tx, caller, meta, &input, StartedBy::Person).await?;
    crate::names::fill(engine, &mut tx, std::slice::from_mut(&mut created), &mut []).await?;
    tx.commit().await?;
    Ok(created)
}

/// [`submit`] inside the caller's open transaction: the owning module (e.g. leave) writes its own
/// record and the approval request atomically, then commits. Same checks, history, audit, job.
pub async fn submit_in(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &SubmitInput,
) -> Result<ApprovalRequest, AppError> {
    submit_in_with_answers(engine, tx, caller, meta, &SubmitRequest::from(input)).await
}

/// [`submit_in`] for a module that also passes on the answers to the extra form fields of its type.
pub async fn submit_in_with_answers(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &SubmitRequest,
) -> Result<ApprovalRequest, AppError> {
    submit_core(engine, tx, caller, meta, input, StartedBy::Module).await
}

/// [`submit_in`] on the chain that belongs to the record `bound_to` ([`crate::config::save_bound_chain`]) instead of
/// the path the type's priorities and conditions choose. Everything else is the same: the steps are copied into the
/// request, so a later change of the chain leaves it as it was sent.
pub async fn submit_in_bound(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &SubmitInput,
    bound_to: Uuid,
) -> Result<ApprovalRequest, AppError> {
    let started_by = StartedBy::ModuleFor { bound_to };
    submit_core(engine, tx, caller, meta, &input.into(), started_by).await
}

/// [`submit_in`] for a module that checked its own right for this person (T-0299): the rights of the approvals themselves
/// are not asked, so a manager may send what his module lets him send about somebody, and a worker may go on in the name of a
/// person who sent the record earlier. Everything else is the same.
pub async fn submit_in_allowed(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &SubmitInput,
) -> Result<ApprovalRequest, AppError> {
    submit_core(
        engine,
        tx,
        caller,
        meta,
        &input.into(),
        StartedBy::ModuleAllowed,
    )
    .await
}

/// Who starts a request: a person through the API, or the module that owns the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartedBy {
    Person,
    Module,
    /// The module, which checked the right itself.
    ModuleAllowed,
    /// The module, on the chain that belongs to this record.
    ModuleFor {
        bound_to: Uuid,
    },
}

async fn submit_core(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &SubmitRequest,
    started_by: StartedBy,
) -> Result<ApprovalRequest, AppError> {
    let me = caller.principal.membership_id;
    let allowed = started_by == StartedBy::ModuleAllowed;
    if !allowed {
        crate::require_module_access(tx, caller).await?;
    }
    let own_subject = engine.org.subject_of_membership(tx, me).await?;
    let on_behalf = input
        .subject_ref
        .is_some_and(|subject| Some(subject) != own_subject);
    let subject_ref = if allowed {
        input.subject_ref.ok_or_else(AppError::internal)?
    } else if on_behalf {
        let subject_ref = input.subject_ref.ok_or_else(AppError::internal)?;
        // The right first, then the lookup; an unknown person answers like one out of reach (403),
        // so the answer never tells whether an id exists (s383-4).
        caller.grants(tx, REQUEST_SUBMIT_ON_BEHALF).await?;
        let subject = engine
            .org
            .subject(tx, subject_ref)
            .await?
            .ok_or(access::AccessDenied)?;
        caller
            .require_for(tx, REQUEST_SUBMIT_ON_BEHALF, &Target::Subject(subject))
            .await?;
        subject_ref
    } else {
        // For yourself: holding the permission at any scope is enough (a TEAM-scoped manager
        // submits his own leave too).
        caller.grants(tx, REQUEST_SUBMIT).await?;
        own_subject
            .ok_or_else(|| AppError::validation(vec![field_error("subject_ref", "NOT_FOUND")]))?
    };
    let request_type = submittable_type(tx, &input.request_type_code, on_behalf).await?;
    if started_by == StartedBy::Person
        && facts_come_from_record(&request_type.code, request_type.module.as_deref())
    {
        return Err(AppError::validation(vec![field_error(
            "request_type_code",
            "STARTS_IN_MODULE",
        )]));
    }
    let now = engine.now();
    let today = saudi_date(now);
    // Who may submit (T-0147): enforced here for self and on-behalf submits alike.
    if !crate::audience::subject_admitted(engine, tx, &request_type.audience, subject_ref, today)
        .await?
    {
        return Err(AppError {
            code: kernel::ErrorCode::Forbidden,
            message: "This request isn't available for this person.".to_owned(),
            details: vec![field_error("request_type_code", "NOT_ELIGIBLE")],
        });
    }
    if request_type.submit_limit.kind != crate::config::SubmitLimitKind::None {
        crate::designer::lock_limit(tx, request_type.id, subject_ref).await?;
        let (reached, next) =
            crate::designer::limit_state(tx, &request_type, subject_ref, now).await?;
        if reached {
            let mut details = vec![field_error("request_type_code", "LIMIT_REACHED")];
            if let Some(next) = next {
                details.push(field_error("next_allowed_on", &next.to_string()));
            }
            return Err(AppError {
                code: kernel::ErrorCode::Conflict,
                message: "The submit limit of this request type is reached.".to_owned(),
                details,
            });
        }
    }
    let subject = engine.org.subject(tx, subject_ref).await?;
    let FormAnswers {
        facts,
        form_version,
        answers,
        files: sent_files,
    } = facts_and_answers(engine, tx, &request_type, input, subject.as_ref(), today).await?;
    let subject_membership = subject.as_ref().and_then(|subject| subject.membership_id);
    let (chain_id, chain_version, steps) = match started_by {
        StartedBy::ModuleFor { bound_to } => {
            let chain = crate::config::bound_chain(tx, &request_type.code, bound_to)
                .await?
                .ok_or_else(|| {
                    tracing::error!("the record names a chain of its own that does not exist");
                    AppError::internal()
                })?;
            (chain.id, chain.version, chain.steps)
        }
        StartedBy::Person | StartedBy::Module | StartedBy::ModuleAllowed => {
            select(engine, tx, &request_type, subject_ref, &facts, on_behalf).await?
        }
    };
    let parties = engine::parties(engine, tx, me, subject_ref, subject_membership).await?;
    let of = engine::PathOf {
        type_code: &request_type.code,
        module: request_type.module.as_deref(),
        entity_ref: input.entity_ref,
    };
    let path = engine::first_active(engine, tx, &parties, &steps, 1, of).await?;
    let step_no = path.step_no;
    let (resolution, decided) = match path.landing {
        engine::Landing::Assigned(resolution) => (resolution, None),
        engine::Landing::Decided(status) => (engine::passing_holder(), Some(status)),
    };
    let active = usize::try_from(step_no - 1)
        .ok()
        .and_then(|index| steps.get(index))
        .ok_or_else(AppError::internal)?;
    let due = if decided.is_some() {
        None
    } else {
        engine::due_at(active, now)
    };
    let (member, role) = engine::split(&resolution.assignee);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
         subject_membership_id, entity_ref, facts, chain_id, chain_version, steps, current_step, \
         assignee_membership_id, assignee_role_code, step_due_at, form_version, answers) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $16, $11, $12, $13, $14, $15) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type.id)
    .bind(me)
    .bind(subject_ref)
    .bind(subject_membership)
    .bind(input.entity_ref)
    .bind(Value::Object(facts))
    .bind(chain_id)
    .bind(chain_version)
    .bind(steps_json(&steps)?)
    .bind(member)
    .bind(role)
    .bind(due)
    .bind(form_version)
    .bind(answers)
    .bind(step_no)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert request"))?;
    if !sent_files.is_empty() {
        crate::request_files::take(tx, caller, meta, id, &sent_files).await?;
    }
    engine::insert_history(
        tx,
        history(id, 1, Some(1), HistoryEvent::Submit, Some(me), None),
    )
    .await?;
    engine::record_passed(tx, id, 1, &path.passed).await?;
    match decided {
        None => engine::after_activation(tx, id, 1, step_no, 1, &resolution, due).await?,
        // The system decided the whole path (T-0236): the request ends in this transaction.
        Some(status) => {
            let row = engine::load(tx, id, true)
                .await?
                .ok_or_else(AppError::internal)?;
            engine::conclude(engine, tx, &row, status, now).await?;
        }
    }
    record(tx, caller, meta, REQUEST_SUBMITTED, id, json!({
        "request_type_code": request_type.code, "chain_id": chain_id, "chain_version": chain_version,
        "on_behalf": on_behalf,
    }))
    .await?;
    let created = engine::load(tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    Ok(to_api(&created))
}

/// The type by code: unknown or disabled → 422; the submit mode must allow this kind of submit.
async fn submittable_type(
    tx: &mut TenantTx,
    code: &str,
    on_behalf: bool,
) -> Result<RequestType, AppError> {
    // A draft is invisible to submitters (T-0147 D1); a stopped type takes no new requests.
    let request_type = find_type_by_code(tx, code)
        .await?
        .filter(|request_type| {
            request_type.enabled
                && request_type.lifecycle == crate::config::TypeLifecycle::Published
        })
        .ok_or_else(|| AppError::validation(vec![field_error("request_type_code", "NOT_FOUND")]))?;
    let allowed = if on_behalf {
        request_type.submit_mode.allows_on_behalf()
    } else {
        request_type.submit_mode.allows_self()
    };
    if !allowed {
        return Err(AppError::validation(vec![field_error(
            "subject_ref",
            "SUBMIT_MODE_NOT_ALLOWED",
        )]));
    }
    Ok(request_type)
}

/// Selects the chain for these facts (design delta D3) and returns its id, version and steps.
/// `on_behalf`: someone other than the subject filed it (`request.on_behalf`, T-0236 G12).
async fn select(
    engine: &Approvals,
    tx: &mut TenantTx,
    request_type: &RequestType,
    subject_ref: Uuid,
    facts: &Facts,
    on_behalf: bool,
) -> Result<(Uuid, i32, Vec<StepSpec>), AppError> {
    let chains = chains_of(tx, request_type.id).await?;
    let candidates: Vec<_> = chains.iter().map(candidate).collect();
    let employee = crate::fact_catalog::employee_facts(
        engine,
        tx,
        subject_ref,
        saudi_date(engine.now()),
        candidates.iter().filter_map(|one| one.condition.as_ref()),
    )
    .await?;
    let facts = crate::condition::selection_facts(facts, on_behalf);
    let chosen = crate::chain::select_chain(&candidates, &facts, &employee).ok_or_else(|| {
        AppError::validation(vec![field_error("request_type_code", "NO_MATCHING_CHAIN")])
    })?;
    let chain = chains
        .into_iter()
        .find(|chain| chain.id == chosen.id)
        .ok_or_else(AppError::internal)?;
    Ok((chain.id, chain.version, chain.steps))
}

// --- decide / cancel / resubmit -------------------------------------------------------------------

/// What a follow-up task needs to know about a decided request (card T-0148: the tasks rule engine).
/// Ids and codes only; no permission check (jobs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUpFacts {
    pub request_type_code: String,
    pub module: Option<String>,
    pub entity_ref: Option<Uuid>,
    /// The person the request is about (an employee id since T-0118).
    pub subject_ref: Uuid,
    pub requester_membership_id: Uuid,
    /// Who approved the last step (none for an AUTO_APPROVE without a person).
    pub last_approver_membership_id: Option<Uuid>,
    /// The approval path the request runs on (T-0236: the tasks of that path).
    pub chain_id: Uuid,
    /// `amount` (or `principal`) from the request facts, in halalas, when the type carries one.
    pub amount: Option<i64>,
    /// The flat request facts the conditions of a task line read (T-0199): codes, whole numbers,
    /// yes / no; never free text of a form.
    pub facts: Facts,
}

/// [`FollowUpFacts`] of request `id`, in the caller's transaction; `None` for an unknown request.
pub async fn follow_up_facts(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<FollowUpFacts>, AppError> {
    let failed = |error: sqlx::Error| AppError::from(db::DbError::from(error));
    let row = sqlx::query(
        "SELECT t.code, t.module, r.entity_ref, r.subject_ref, r.requester_membership_id, r.chain_id, r.facts, \
           (SELECT h.actor_membership_id FROM approval_history h \
            WHERE h.tenant_id = r.tenant_id AND h.request_id = r.id AND h.event = 'APPROVE' \
            ORDER BY h.occurred_at DESC, h.id DESC LIMIT 1) AS last_approver \
         FROM approval_requests r JOIN approval_request_types t ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
         WHERE r.tenant_id = $1 AND r.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failed)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let facts: Value = row.try_get("facts").map_err(failed)?;
    let amount = ["amount", "principal"]
        .iter()
        .find_map(|key| facts.get(*key).and_then(Value::as_i64));
    Ok(Some(FollowUpFacts {
        request_type_code: row.try_get("code").map_err(failed)?,
        module: row.try_get("module").map_err(failed)?,
        entity_ref: row.try_get("entity_ref").map_err(failed)?,
        subject_ref: row.try_get("subject_ref").map_err(failed)?,
        requester_membership_id: row.try_get("requester_membership_id").map_err(failed)?,
        last_approver_membership_id: row.try_get("last_approver").map_err(failed)?,
        chain_id: row.try_get("chain_id").map_err(failed)?,
        amount,
        facts: match facts {
            Value::Object(facts) => facts,
            _ => Facts::new(),
        },
    }))
}

/// The requests about the member `me` of the kinds he must not know of (`subject_told`), and the records they are for, in the
/// caller's transaction: for whoever leaves them out of what it shows him.
pub async fn untold_about(
    tx: &mut TenantTx,
    org: &dyn crate::org::OrgDirectory,
    me: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    let subject_ref = org.subject_of_membership(tx, me).await?;
    sqlx::query_scalar(
        "SELECT x.id FROM approval_requests r JOIN approval_request_types t \
           ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
           CROSS JOIN LATERAL (VALUES (r.id), (r.entity_ref)) AS x (id) \
         WHERE r.tenant_id = $1 AND (r.subject_ref = $2 OR r.subject_membership_id = $3) \
           AND r.requester_membership_id <> $3 AND t.code = ANY($4) AND x.id IS NOT NULL \
         ORDER BY x.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(subject_ref)
    .bind(me)
    .bind(crate::kinds::untold_codes())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the requests a person is not told of"))
}

/// The membership that submitted request `id` (in the caller's transaction, no permission check):
/// for module rules such as "the person who recorded a violation never decides its objection"
/// (discipline, T-0142). `None` for an unknown request.
pub async fn requester_of(tx: &mut TenantTx, id: Uuid) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT requester_membership_id FROM approval_requests WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| AppError::from(db::DbError::from(error)))
}

/// Is `member` the requester of request `id`, or did he take part in deciding it (T-0199 D8)? The
/// person the request is about is not a party by that alone. `None` for an unknown request. No
/// permission check, in the caller's transaction.
pub async fn is_party(tx: &mut TenantTx, id: Uuid, member: Uuid) -> Result<Option<bool>, AppError> {
    Ok(match requester_of(tx, id).await? {
        None => None,
        Some(requester) => Some(requester == member || acted_on(tx, id, member).await?),
    })
}

/// Is the caller a decider of request `id`, whatever kind of step is his (direct manager, head of
/// department, role pool, named person, a delegate): he decided on it, or he may decide it now? For a
/// module that shows a decider its record without its own read right (T-0233). False for an unknown
/// request. No permission check, in the caller's transaction.
pub async fn is_decider(
    engine: &Approvals,
    tx: &mut TenantTx,
    principal: &Principal,
    id: Uuid,
) -> Result<bool, AppError> {
    let Some(request) = engine::load(tx, id, false).await? else {
        return Ok(false);
    };
    if acted_on(tx, id, principal.membership_id).await? {
        return Ok(true);
    }
    Ok(authority(engine, tx, &request, principal, engine.now())
        .await?
        .is_some())
}

/// Is the caller a step of request `id`'s own path (s876-8)? He decided on it or it was handed to him, he may
/// decide it now, or a step of the path (also a later one, or once the request is closed) is his as the
/// path resolves today. Never the requester or the subject; cancelling a request is no step of it. False
/// for an unknown request. No permission check, in the caller's transaction.
pub async fn is_in_path(
    engine: &Approvals,
    tx: &mut TenantTx,
    principal: &Principal,
    id: Uuid,
) -> Result<bool, AppError> {
    match engine::load(tx, id, false).await? {
        Some(request) => in_path(engine, tx, principal, &request).await,
        None => Ok(false),
    }
}

async fn in_path(
    engine: &Approvals,
    tx: &mut TenantTx,
    principal: &Principal,
    request: &RequestRow,
) -> Result<bool, AppError> {
    let me = principal.membership_id;
    let parties = engine::parties(
        engine,
        tx,
        request.requester,
        request.subject_ref,
        request.subject_membership,
    )
    .await?;
    if parties.is_excluded(me) {
        return Ok(false);
    }
    let took_part: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM approval_history WHERE tenant_id = $1 AND request_id = $2 \
           AND ((event IN ('APPROVE', 'REJECT', 'RETURN') \
                 AND (actor_membership_id = $3 OR on_behalf_of_membership_id = $3)) \
                OR (event <> 'REMIND' AND to_membership_id = $3)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .bind(me)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check the deciders of a request"))?;
    if took_part
        || authority(engine, tx, request, principal, engine.now())
            .await?
            .is_some()
    {
        return Ok(true);
    }
    let subject = engine.org.subject(tx, request.subject_ref).await?;
    for (index, step) in request.steps.iter().enumerate() {
        let resolution = engine::resolve(engine, tx, &parties, step).await?;
        let last = index + 1 == request.steps.len();
        if engine::skip_reason(step, &resolution, last).is_some() {
            continue;
        }
        let his = match &resolution.assignee {
            Assignee::Member(member) => *member == me,
            Assignee::Role(code) => holds_role_for(tx, me, code, subject.as_ref()).await?,
        };
        if his {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Do the facts of this type come from a module's record (T-0186)? True for every built-in type, by
/// owning module or by code. The module writes them with its record, which does not change while the
/// request waits or is returned: a resubmit keeps them. A company-defined type has no record, its
/// facts are what the requester says. For the same reason only the module starts one (T-0188).
pub(crate) fn facts_come_from_record(code: &str, module: Option<&str>) -> bool {
    module.is_some() || crate::money::is_classified_builtin(code)
}

/// Is request `id` returned to who sent it? Row-locked, so it is not sent again before the caller's transaction ends: for a
/// module that lets him change its record meanwhile (T-0299). No permission check.
pub async fn lock_returned(tx: &mut TenantTx, id: Uuid) -> Result<bool, AppError> {
    Ok(engine::load(tx, id, true)
        .await?
        .is_some_and(|request| request.status == RequestStatus::Returned))
}

/// The status of request `id` (in the caller's transaction, no permission check), for the module that
/// owns its record. `None` for an unknown request.
pub async fn status_of(tx: &mut TenantTx, id: Uuid) -> Result<Option<RequestStatus>, AppError> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM approval_requests WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read request status"))?;
    Ok(status.as_deref().map(RequestStatus::from_db))
}

/// When request `id` got its final decision, by the engine's clock (in the caller's transaction, no permission
/// check), for the module that owns its record. `None` for an unknown request or one still open.
pub async fn decided_at(tx: &mut TenantTx, id: Uuid) -> Result<Option<DateTime<Utc>>, AppError> {
    let at: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
        "SELECT decided_at FROM approval_requests WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read request decision time"))?;
    Ok(at.flatten())
}

/// APPROVE / REJECT / RETURN the active step. Only the step's assignee, a member of its role pool
/// (with a scope covering the subject) or an active delegate of the assigned person may decide;
/// the requester and the subject never can (spec §6).
pub async fn decide(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &DecisionInput,
) -> Result<ApprovalRequest, AppError> {
    decide_one(engine, caller, meta, id, input, false).await
}

/// [`decide`]; `with_others` = one of several chosen in a list ([`crate::bulk`]), where a request that has to be looked at alone is refused.
pub(crate) async fn decide_one(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &DecisionInput,
    with_others: bool,
) -> Result<ApprovalRequest, AppError> {
    let comment = comment_of(input.comment.as_deref())?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let request = engine::load(&mut tx, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    let now = engine.now();
    let on_behalf_of = authority(engine, &mut tx, &request, &caller.principal, now)
        .await?
        .ok_or_else(|| AppError::from(access::AccessDenied))?;
    if request.status != RequestStatus::InApproval {
        return Err(conflict(
            "This request is no longer waiting for a decision.",
        ));
    }
    if with_others {
        // Only now: whoever may not decide it does not learn what it is about.
        let mut alone = crate::bulk::Alone::default();
        if let Some(refusal) = alone.refusal(&mut tx, &request).await? {
            return Err(refusal.error());
        }
    }
    if request.activation != input.activation {
        let message = "This request changed since you opened it. Reload it.";
        return Err(if with_others {
            crate::stand_in::refused("activation", "CHANGED", message)
        } else {
            conflict(message)
        });
    }
    if input.decision == Decision::Approve {
        let me = caller.principal.membership_id;
        crate::stand_in::check_ordinary_approval(engine, &mut tx, &request, me, on_behalf_of)
            .await?;
    }
    let event = match input.decision {
        Decision::Approve => HistoryEvent::Approve,
        Decision::Reject => HistoryEvent::Reject,
        Decision::Return => HistoryEvent::Return,
    };
    let mut row = history(
        id,
        request.round,
        request.current_step,
        event,
        Some(caller.principal.membership_id),
        comment,
    );
    row.on_behalf_of = on_behalf_of;
    conclude(engine, &mut tx, &request, input.decision, row).await?;
    let mut after = json!({
        "decision": event.db_value(), "round": request.round, "step": request.current_step,
        "on_behalf_of_membership_id": on_behalf_of,
    });
    if with_others {
        after["with_others"] = json!(true);
    }
    record(&mut tx, caller, meta, REQUEST_DECIDED, id, after).await?;
    let after = engine::load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    let view = named(engine, &mut tx, caller, &after).await?;
    tx.commit().await?;
    Ok(view)
}

/// Carries a decision out, after the decider's authority was checked: the owning modules' guards, the
/// history `row`, then the next step or the end of the round.
pub(crate) async fn conclude(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    decision: Decision,
    row: History,
) -> Result<(), AppError> {
    engine
        .check_decide(
            tx,
            crate::DecideAttempt {
                request_type_code: &request.type_code,
                module: request.module.as_deref(),
                entity_ref: request.entity_ref,
                decision,
                last_step: usize::try_from(request.current_step.unwrap_or(0))
                    .is_ok_and(|step| step >= request.steps.len()),
                decider: row.actor,
            },
        )
        .await?;
    let decider = row.actor;
    engine::insert_history(tx, row).await?;
    let now = engine.now();
    match decision {
        Decision::Approve => {
            engine::advance(engine, tx, request, now).await?;
            tell_last_approval(engine, tx, request, decider).await
        }
        Decision::Reject => engine::finish(tx, request, RequestStatus::Rejected, now).await,
        Decision::Return => engine::finish(tx, request, RequestStatus::Returned, now).await,
    }
}

/// Tells the modules when this approval approved the request: also when it was not the last step, and the others were passed.
async fn tell_last_approval(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    decider: Option<Uuid>,
) -> Result<(), AppError> {
    let (false, Some(decider)) = (engine.last_approvals.is_empty(), decider) else {
        return Ok(());
    };
    if status_of(tx, request.id).await? != Some(RequestStatus::Approved) {
        return Ok(());
    }
    for told in &engine.last_approvals {
        let approval = crate::ApprovalGiven {
            request_type_code: &request.type_code,
            entity_ref: request.entity_ref,
            decider,
        };
        told.given(tx, approval).await?;
    }
    Ok(())
}

/// The requester cancels an IN_APPROVAL or RETURNED request; HR with
/// `approvals.request.cancel_any` (scope covering the subject) cancels anyone's. The owning
/// module's [`crate::CancelGuard`]s may still refuse (e.g. discipline: never one's own penalty).
pub async fn cancel(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CancelInput,
) -> Result<ApprovalRequest, AppError> {
    let comment = comment_of(input.comment.as_deref())?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let request = engine::load(&mut tx, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    let me = caller.principal.membership_id;
    if request.requester != me && untold_subject(engine, &mut tx, &request, me).await? {
        return Err(AppError::not_found());
    }
    let requester_may = requester_may_cancel(&mut tx, caller, &request).await?;
    if !requester_may {
        let target = subject_target(engine, &mut tx, &request).await?;
        caller
            .require_for(&mut tx, REQUEST_CANCEL_ANY, &target)
            .await?;
    }
    module_on_cancel(engine, &mut tx, caller, &request).await??;
    if !cancellable(request.status) {
        return Err(conflict("This request can no longer be cancelled."));
    }
    engine::insert_history(
        &mut tx,
        history(
            id,
            request.round,
            request.current_step,
            HistoryEvent::Cancel,
            Some(caller.principal.membership_id),
            comment,
        ),
    )
    .await?;
    engine::finish(&mut tx, &request, RequestStatus::Cancelled, engine.now()).await?;
    record(
        &mut tx,
        caller,
        meta,
        REQUEST_CANCELLED_ACTION,
        id,
        json!({"round": request.round}),
    )
    .await?;
    let after = engine::load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    let mut view = named(engine, &mut tx, caller, &after).await?;
    if !requester_may {
        withhold_pay(engine, &mut tx, caller, &after, &mut view).await?;
    }
    tx.commit().await?;
    Ok(view)
}

/// The requester cancels his own request unless the type forbids it (T-0147: then only
/// `approvals.request.cancel_any`).
async fn requester_may_cancel(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request: &RequestRow,
) -> Result<bool, AppError> {
    Ok(request.requester == caller.principal.membership_id
        && crate::config::find_type(tx, request.request_type_id)
            .await?
            .is_none_or(|request_type| request_type.requester_can_cancel))
}

/// What the owning modules say to a cancel by the caller: the inner error is their refusal, the outer one
/// a failure to ask.
async fn module_on_cancel(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request: &RequestRow,
) -> Result<Result<(), AppError>, AppError> {
    if engine.cancel_guards.is_empty() {
        return Ok(Ok(()));
    }
    // The subject's membership as of now (an employee record may be linked after submit).
    let live = engine
        .org
        .subject(tx, request.subject_ref)
        .await?
        .and_then(|subject| subject.membership_id);
    Ok(engine.check_cancel(&crate::CancelAttempt {
        request_type_code: &request.type_code,
        subject_ref: request.subject_ref,
        subject_membership: live.or(request.subject_membership),
        caller_membership: caller.principal.membership_id,
    }))
}

const fn cancellable(status: RequestStatus) -> bool {
    matches!(status, RequestStatus::InApproval | RequestStatus::Returned)
}

/// Would [`cancel`] let the caller cancel `request` now? The same questions, without a refusal.
async fn may_cancel(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request: &RequestRow,
) -> Result<bool, AppError> {
    if !cancellable(request.status) {
        return Ok(false);
    }
    if !requester_may_cancel(tx, caller, request).await? {
        let target = subject_target(engine, tx, request).await?;
        let covered = caller
            .access
            .grants(tx, &caller.principal, REQUEST_CANCEL_ANY)
            .await?
            .covers(&caller.principal, &target);
        if !covered {
            return Ok(false);
        }
    }
    Ok(module_on_cancel(engine, tx, caller, request).await?.is_ok())
}

/// Would [`resubmit`] take `request` from the caller now? The same questions, without a refusal; what he
/// changes is judged when he sends it.
async fn may_resubmit(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request: &RequestRow,
) -> Result<bool, AppError> {
    let open = request.requester == caller.principal.membership_id
        && request.status == RequestStatus::Returned
        && !return_is_final(&request.type_code)
        && crate::config::find_type(tx, request.request_type_id)
            .await?
            .is_some_and(|request_type| request_type.enabled);
    if !open {
        return Ok(false);
    }
    match engine.check_resubmit(tx, request).await {
        Ok(()) => Ok(true),
        Err(error) if error.is_server_error() => Err(error),
        Err(_) => Ok(false),
    }
}

/// The owning module takes the request of its own record back for its requester, inside the module's
/// transaction (T-0257: an employee withdraws his resignation until it is finally approved). Unlike
/// [`cancel`] the type's `requester_can_cancel` setting is not asked: the module has decided that this
/// requester may always withdraw. Only the requester himself (anyone else: 404); 409 when the request
/// is no longer IN_APPROVAL or RETURNED. History, the `request.cancelled` event and the audit row are
/// those of a cancel.
pub async fn withdraw_in(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let me = caller.principal.membership_id;
    let request = engine::load(tx, id, true)
        .await?
        .filter(|request| request.requester == me)
        .ok_or_else(AppError::not_found)?;
    if !matches!(
        request.status,
        RequestStatus::InApproval | RequestStatus::Returned
    ) {
        return Err(conflict("This request can no longer be cancelled."));
    }
    engine::insert_history(
        tx,
        history(
            id,
            request.round,
            request.current_step,
            HistoryEvent::Cancel,
            Some(me),
            None,
        ),
    )
    .await?;
    engine::finish(tx, &request, RequestStatus::Cancelled, engine.now()).await?;
    record(
        tx,
        caller,
        meta,
        REQUEST_CANCELLED_ACTION,
        id,
        json!({"round": request.round}),
    )
    .await
}

/// The module that owns the record of a request ends it while it waits (IN_APPROVAL or RETURNED), inside its
/// own transaction: the record it was asked for is gone or no longer stands (attendance: the shift of the day
/// was removed, T-0262 S3). The caller's right is the module's own (the change that removed the record); no
/// cancel guard is asked. `module` must be the module of the request. The CANCEL history row carries `reason`
/// (a lowercase code) and `actor`; the usual `request.cancelled` event follows. Audited. False: the request no
/// longer waits, nothing was changed.
pub async fn cancel_by_module(
    engine: &Approvals,
    tx: &mut TenantTx,
    (actor, meta): (&Actor, &RequestMeta),
    module: &str,
    id: Uuid,
    reason: &'static str,
) -> Result<bool, AppError> {
    let request = engine::load(tx, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    if request.module.as_deref() != Some(module) {
        return Err(AppError::internal());
    }
    if !matches!(
        request.status,
        RequestStatus::InApproval | RequestStatus::Returned
    ) {
        return Ok(false);
    }
    let by = match actor {
        Actor::User { membership_id, .. } => *membership_id,
        Actor::System | Actor::Platform => None,
    };
    let mut row = history(
        id,
        request.round,
        request.current_step,
        HistoryEvent::Cancel,
        by,
        None,
    );
    row.reason = Some(reason);
    engine::insert_history(tx, row).await?;
    engine::finish(tx, &request, RequestStatus::Cancelled, engine.now()).await?;
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action: REQUEST_CANCELLED_ACTION,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before: None,
            after: Some(json!({"round": request.round, "reason": reason, "by_module": module})),
        },
    )
    .await?;
    Ok(true)
}

/// The requester resubmits a RETURNED request: a new round, the chain selected again for the
/// (possibly edited) facts, a new steps snapshot. Earlier rounds' history stays (spec §12). 409
/// `request_type_code: SENT_FROM_RECORD` for a type whose module sends a new request (payroll run).
/// A built-in type keeps the facts of its record: `input.facts` is ignored (T-0186).
pub async fn resubmit(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ResubmitInput,
) -> Result<ApprovalRequest, AppError> {
    let comment = comment_of(input.comment.as_deref())?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let request = engine::load(&mut tx, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    if request.requester != caller.principal.membership_id {
        return Err(access::AccessDenied.into());
    }
    if request.status != RequestStatus::Returned {
        return Err(conflict("Only a returned request can be resubmitted."));
    }
    if return_is_final(&request.type_code) {
        let mut refused = conflict(
            "This request was returned for good: correct the record itself and send it for approval again.",
        );
        refused.details = vec![field_error("request_type_code", "SENT_FROM_RECORD")];
        return Err(refused);
    }
    engine.check_resubmit(&mut tx, &request).await?;
    let request_type = crate::config::find_type(&mut tx, request.request_type_id)
        .await?
        .filter(|request_type| request_type.enabled)
        .ok_or_else(|| AppError::validation(vec![field_error("request_type_code", "NOT_FOUND")]))?;
    // A form request's facts come from its answers (kept as submitted): no new facts (T-0147).
    if request.form_version.is_some()
        && request_type.module.is_none()
        && given(input.facts.as_ref())
    {
        return Err(AppError::validation(vec![field_error(
            "facts",
            "NOT_ALLOWED",
        )]));
    }
    let from_record = facts_come_from_record(&request.type_code, request_type.module.as_deref());
    let mut facts = match &input.facts {
        Some(facts) if !from_record && (request.form_version.is_none() || given(Some(facts))) => {
            facts_of(Some(facts))?
        }
        _ => request.facts.clone(),
    };
    let now = engine.now();
    // Corrected answers (T-0147 G6): validated against the request's OWN form version.
    let mut new_answers = None;
    if given(input.answers.as_ref()) {
        let version = request
            .form_version
            .ok_or_else(|| AppError::validation(vec![field_error("answers", "NOT_ALLOWED")]))?;
        let fields = crate::designer::fields_of(&mut tx, request.request_type_id, version).await?;
        let answers =
            crate::form::validate_answers(&fields, input.answers.as_ref(), saudi_date(now))
                .map_err(AppError::validation)?;
        let subject = engine.org.subject(&mut tx, request.subject_ref).await?;
        check_employee_answers(engine, &mut tx, &answers, subject.as_ref()).await?;
        if request_type.module.is_none() {
            facts = Facts::new();
        } else {
            // A built-in request keeps its module facts; the old answer facts are replaced.
            facts.retain(|key, _| !crate::form::is_field_key(key));
        }
        facts.extend(answers.facts);
        validate_facts(&facts)?;
        // The files the corrected answers no longer name go; new ones come in.
        if fields
            .iter()
            .any(|field| field.field_type == FieldType::Attachment)
        {
            crate::request_files::take(&mut tx, caller, meta, id, &answers.files).await?;
        }
        new_answers = Some(Value::Object(answers.values));
    }
    let (chain_id, chain_version, steps) = select(
        engine,
        &mut tx,
        &request_type,
        request.subject_ref,
        &facts,
        request.subject_membership != Some(request.requester),
    )
    .await?;
    let parties = engine::parties(
        engine,
        &mut tx,
        request.requester,
        request.subject_ref,
        request.subject_membership,
    )
    .await?;
    let of = engine::PathOf {
        type_code: &request_type.code,
        module: request_type.module.as_deref(),
        entity_ref: request.entity_ref,
    };
    let path = engine::first_active(engine, &mut tx, &parties, &steps, 1, of).await?;
    let step_no = path.step_no;
    let (resolution, decided): (Resolution, Option<RequestStatus>) = match path.landing {
        engine::Landing::Assigned(resolution) => (resolution, None),
        engine::Landing::Decided(status) => (engine::passing_holder(), Some(status)),
    };
    let active = usize::try_from(step_no - 1)
        .ok()
        .and_then(|index| steps.get(index))
        .ok_or_else(AppError::internal)?;
    let due = if decided.is_some() {
        None
    } else {
        engine::due_at(active, now)
    };
    let (member, role) = engine::split(&resolution.assignee);
    let row = sqlx::query(
        "UPDATE approval_requests SET status = 'IN_APPROVAL', round = round + 1, facts = $3, chain_id = $4, \
         chain_version = $5, steps = $6, current_step = $11, assignee_membership_id = $7, assignee_role_code = $8, \
         activation = activation + 1, step_due_at = $9, submitted_at = $10, decided_at = NULL, \
         answers = COALESCE($12, answers) \
         WHERE tenant_id = $1 AND id = $2 RETURNING round, activation",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(Value::Object(facts))
    .bind(chain_id)
    .bind(chain_version)
    .bind(steps_json(&steps)?)
    .bind(member)
    .bind(role)
    .bind(due)
    .bind(now)
    .bind(step_no)
    .bind(new_answers)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("resubmit request"))?;
    let round: i32 = row.try_get("round").map_err(query_failed("read round"))?;
    let activation: i32 = row
        .try_get("activation")
        .map_err(query_failed("read activation"))?;
    engine::insert_history(
        &mut tx,
        history(
            id,
            round,
            Some(1),
            HistoryEvent::Resubmit,
            Some(caller.principal.membership_id),
            comment,
        ),
    )
    .await?;
    engine::record_passed(&mut tx, id, round, &path.passed).await?;
    match decided {
        None => {
            engine::after_activation(&mut tx, id, round, step_no, activation, &resolution, due)
                .await?;
        }
        // The system decided the whole path (T-0236): the new round ends in this transaction.
        Some(status) => {
            let row = engine::load(&mut tx, id, true)
                .await?
                .ok_or_else(AppError::internal)?;
            engine::conclude(engine, &mut tx, &row, status, now).await?;
        }
    }
    record(
        &mut tx,
        caller,
        meta,
        REQUEST_RESUBMITTED,
        id,
        json!({
            "round": round, "chain_id": chain_id, "chain_version": chain_version,
        }),
    )
    .await?;
    let after = engine::load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    let view = named(engine, &mut tx, caller, &after).await?;
    tx.commit().await?;
    Ok(view)
}

// --- reads ----------------------------------------------------------------------------------------

/// The request with steps and full history. Visible to the requester, the subject, anyone who
/// decided on it or may decide it now, whoever it waited for when its module closed it, and HR with `approvals.request.read`
/// covering the subject.
pub async fn get(
    engine: &Approvals,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<RequestDetail, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let request = engine::load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    let sees_answers = sees_answers(engine, &mut tx, caller, &request).await?;
    // A party to the request sees its amounts; anyone else needs the module's right (T-0206).
    let me = caller.principal.membership_id;
    let can_decide = authority(engine, &mut tx, &request, &caller.principal, engine.now())
        .await?
        .is_some();
    let involved = request.requester == me
        || request.subject_membership == Some(me)
        || can_decide
        || acted_on(&mut tx, id, me).await?
        || waited_for(engine, &mut tx, &request, me).await?;
    let (answers, form_fields) = match request.form_version {
        Some(version) => {
            let fields =
                crate::designer::fields_of(&mut tx, request.request_type_id, version).await?;
            let answers = if sees_answers {
                answers_of(&mut tx, id).await?
            } else {
                None
            };
            (answers, fields)
        }
        None => (None, Vec::new()),
    };
    let rows = sqlx::query(concat!(
        "SELECT ",
        history_columns!(),
        " FROM approval_history WHERE tenant_id = $1 AND request_id = $2 ORDER BY occurred_at, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read history"))?;
    let mut history = rows.iter().map(to_entry).collect::<Result<Vec<_>, _>>()?;
    let mut view = to_api(&request);
    let facts_withheld = if involved {
        false
    } else {
        withhold_pay(engine, &mut tx, caller, &request, &mut view).await?
    };
    // A decider sees the amounts of his request, the exact share of a wage only with the payroll right (T-0233b).
    crate::shares::band(engine, &mut tx, caller, std::slice::from_mut(&mut view)).await?;
    if can_decide {
        view.approve_refusal =
            crate::stand_in::approve_refusal(engine, &mut tx, &request, me, false).await?;
    }
    let can_approve = can_decide && view.approve_refusal.is_none();
    let last_reminded = crate::remind::last_sent(&mut tx, &[id]).await?.remove(&id);
    let may_try = request.status == RequestStatus::InApproval
        && request.requester != me
        && request.subject_membership != Some(me)
        && view.assignee_membership_id != Some(me);
    let can_act_for = may_try && {
        let target = subject_target(engine, &mut tx, &request).await?;
        caller
            .access
            .grants(&mut tx, &caller.principal, crate::REQUEST_ACT_FOR)
            .await?
            .covers(&caller.principal, &target)
            && crate::stand_in::module_lets_take(engine, &mut tx, &request, me).await?
    };
    let can_remind = crate::remind::may_remind(
        request.status == RequestStatus::InApproval,
        view.assignee_membership_id,
        last_reminded,
        me,
        saudi_date(engine.now()),
    ) && (request.requester == me || {
        let target = subject_target(engine, &mut tx, &request).await?;
        caller
            .access
            .grants(&mut tx, &caller.principal, REQUEST_READ)
            .await?
            .covers(&caller.principal, &target)
    });
    let requester_work = if request.subject_membership == Some(me) && request.requester != me {
        None
    } else {
        engine.org.work_of(&mut tx, request.requester).await?
    };
    let can_cancel = may_cancel(engine, &mut tx, caller, &request).await?;
    let can_resubmit = may_resubmit(engine, &mut tx, caller, &request).await?;
    crate::names::fill(
        engine,
        &mut tx,
        std::slice::from_mut(&mut view),
        &mut history,
    )
    .await?;
    if !sees_answers {
        view.attachment_count = 0;
    }
    tx.commit().await?;
    Ok(RequestDetail {
        steps: request.steps.clone(),
        form_version: request.form_version,
        request: view,
        history,
        answers,
        form_fields,
        facts_withheld,
        can_decide,
        can_approve,
        last_reminded_at: last_reminded.map(Timestamp::from),
        can_remind,
        requester_work,
        can_act_for,
        // The rule of `decide` is one for all three decisions.
        can_return: can_decide,
        can_cancel,
        can_resubmit,
    })
}

/// What one reader of a request may be told beside its page (T-0209: the tasks that will follow).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestReader {
    pub status: RequestStatus,
    /// `false` = he may open the request but not what was answered in it: the person it is about when
    /// somebody else sent it.
    pub sees_answers: bool,
    /// A fact of the request is withheld from him ([`withhold_pay`], the share of a wage): nothing that
    /// depends on facts may be told.
    pub facts_hidden: bool,
}

/// What `caller` may be told of request `id`, by the rules of [`get`]. 404 unknown, 403 for whoever may
/// not open it.
pub async fn reader_of(
    engine: &Approvals,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<RequestReader, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let request = engine::load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    let sees_answers = sees_answers(engine, &mut tx, caller, &request).await?;
    let me = caller.principal.membership_id;
    let involved = request.requester == me
        || request.subject_membership == Some(me)
        || authority(engine, &mut tx, &request, &caller.principal, engine.now())
            .await?
            .is_some()
        || acted_on(&mut tx, id, me).await?
        || waited_for(engine, &mut tx, &request, me).await?;
    let mut view = to_api(&request);
    if !involved {
        withhold_pay(engine, &mut tx, caller, &request, &mut view).await?;
    }
    crate::shares::band(engine, &mut tx, caller, std::slice::from_mut(&mut view)).await?;
    let facts_hidden = request
        .facts
        .keys()
        .any(|key| view.facts.get(key).is_none());
    tx.commit().await?;
    Ok(RequestReader {
        status: request.status,
        sees_answers,
        facts_hidden,
    })
}

/// Leaves the amounts out of `view` for a reader who is no party to the request and lacks the module's
/// right to them (T-0206): seeing that a request exists is not seeing what somebody is paid.
async fn withhold_pay(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request: &RequestRow,
    view: &mut ApprovalRequest,
) -> Result<bool, AppError> {
    let Some(pay) = crate::money::pay_facts(&request.type_code) else {
        return Ok(false);
    };
    let target = if pay.company_wide {
        Target::Tenant
    } else {
        subject_target(engine, tx, request).await?
    };
    let sees = caller
        .access
        .grants(tx, &caller.principal, pay.permission)
        .await?
        .covers(&caller.principal, &target);
    if sees {
        return Ok(false);
    }
    let mut facts = request.facts.clone();
    let withheld = pay.take_from(&mut facts);
    view.facts = Value::Object(facts);
    Ok(withheld)
}

/// The audit event of a printed request (T-0206), for the caller who just read it with [`get`].
pub async fn record_print(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    record(
        &mut tx,
        caller,
        meta,
        REQUEST_PRINTED,
        id,
        json!({"format": "PDF"}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Does the caller see what the form of this request was answered with, and open its files? The
/// requester, the deciders and the holders of `approvals.request.read` in reach do; the subject alone
/// does not (T-0147). 403 for a person who may not see the request at all.
pub(crate) async fn sees_answers(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request: &RequestRow,
) -> Result<bool, AppError> {
    let me = caller.principal.membership_id;
    if request.requester != me && untold_subject(engine, tx, request, me).await? {
        return Err(AppError::not_found());
    }
    // A kind only its path and the owning module's readers open (s876-1): `approvals.request.read` alone
    // is not enough, and a step of the path needs no other right.
    let right = crate::kinds::kind(&request.type_code).and_then(|kind| kind.reader_right);
    if let Some(right) = right
        && request.requester != me
        && request.subject_membership != Some(me)
    {
        if in_path(engine, tx, &caller.principal, request).await? {
            return Ok(true);
        }
        caller.require_for(tx, right, &Target::Tenant).await?;
    }
    let decider = acted_on(tx, request.id, me).await?
        || authority(engine, tx, request, &caller.principal, engine.now())
            .await?
            .is_some()
        || waited_for(engine, tx, request, me).await?;
    if request.requester == me || decider {
        return Ok(true);
    }
    let target = subject_target(engine, tx, request).await?;
    if request.subject_membership == Some(me) {
        let grants = caller
            .access
            .grants(tx, &caller.principal, REQUEST_READ)
            .await?;
        return Ok(grants.covers(&caller.principal, &target));
    }
    caller.require_for(tx, REQUEST_READ, &target).await?;
    Ok(true)
}

/// Is `me` the person `request` is about, of a kind he is not told of ([`crate::kinds`] `subject_told`)?
pub(crate) async fn untold_subject(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    me: Uuid,
) -> Result<bool, AppError> {
    if crate::kinds::subject_told(&request.type_code) {
        return Ok(false);
    }
    Ok(request.subject_membership == Some(me)
        || engine.org.subject_of_membership(tx, me).await? == Some(request.subject_ref))
}

/// The stored answers of one request. Only [`get`] reads them, after its visibility check.
pub(crate) async fn answers_of(tx: &mut TenantTx, id: Uuid) -> Result<Option<Value>, AppError> {
    sqlx::query_scalar::<_, Option<Value>>(
        "SELECT answers FROM approval_requests WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read answers"))
    .map(Option::flatten)
}

/// The two halves of one's own requests (T-0298).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequestState {
    /// Waits for a decision or was sent back to the requester.
    Open,
    /// Approved, rejected or cancelled.
    Closed,
}

impl RequestState {
    const fn holds(self, status: RequestStatus) -> bool {
        let open = matches!(status, RequestStatus::InApproval | RequestStatus::Returned);
        match self {
            RequestState::Open => open,
            RequestState::Closed => !open,
        }
    }
}

/// Which of his own requests the caller wants; unset = all. Both set: both hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MyRequestsFilter {
    /// See [`Found`].
    pub q: Option<String>,
    pub status: Option<RequestStatus>,
    pub state: Option<RequestState>,
}

impl MyRequestsFilter {
    /// The states that fit; `None` = every one.
    fn statuses(&self) -> Option<Vec<&'static str>> {
        if self.status.is_none() && self.state.is_none() {
            return None;
        }
        let all = [
            RequestStatus::InApproval,
            RequestStatus::Approved,
            RequestStatus::Rejected,
            RequestStatus::Returned,
            RequestStatus::Cancelled,
        ];
        let fits = |status: &RequestStatus| {
            self.status.is_none_or(|wanted| wanted == *status)
                && self.state.is_none_or(|state| state.holds(*status))
        };
        Some(
            all.into_iter()
                .filter(fits)
                .map(RequestStatus::db_value)
                .collect(),
        )
    }
}

/// What a search in the lists of one person looks for: text in the type's names, the number of a request (the last 8
/// characters of its id, whole or its first 4 or more), or the people of the request. Nothing typed = every row.
pub(crate) struct Found {
    text: Option<String>,
    people: Option<Vec<Uuid>>,
}

/// The fewest characters that are read as the start of a request number.
const NUMBER_MIN: usize = 4;

impl Found {
    pub(crate) async fn by(
        engine: &Approvals,
        tx: &mut TenantTx,
        q: Option<&str>,
    ) -> Result<Self, AppError> {
        let text = crate::overview::search_text(q)?;
        let people = match text {
            Some(text) => Some(engine.org.matching(tx, text).await?),
            None => None,
        };
        Ok(Found {
            text: text.map(str::to_lowercase),
            people,
        })
    }

    pub(crate) fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The typed text when it may be a number.
    pub(crate) fn number(&self) -> Option<&str> {
        self.text()
            .filter(|text| text.chars().count() >= NUMBER_MIN)
    }

    pub(crate) fn people(&self) -> Option<&[Uuid]> {
        self.people.as_deref()
    }
}

/// The rows a [`Found`] leaves, on `approval_requests r` and its type `t`: `$3` text, `$4` number, `$5` people.
macro_rules! found {
    () => {
        " AND ($3::text IS NULL OR strpos(lower(t.name_ar), $3) > 0 OR strpos(lower(t.name_en), $3) > 0 \
               OR starts_with(right(r.id::text, 8), $4::text) \
               OR r.subject_ref = ANY($5::uuid[]) OR r.requester_membership_id = ANY($5))"
    };
}
pub(crate) use found;

/// The caller's own requests, newest first.
pub async fn list_mine(
    engine: &Approvals,
    caller: &Caller<'_>,
    page: &PageRequest,
) -> Result<RequestPage, AppError> {
    list_mine_of(engine, caller, &MyRequestsFilter::default(), page).await
}

/// How many of the caller's own requests that fit `q` are in each state: those of [`list_mine_of`].
pub async fn count_mine(
    engine: &Approvals,
    caller: &Caller<'_>,
    q: Option<&str>,
) -> Result<crate::counts::RequestStatusCounts, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let found = Found::by(engine, &mut tx, q).await?;
    let rows: Vec<(String, i64)> = sqlx::query_as(concat!(
        "SELECT r.status, count(*) FROM approval_requests r JOIN approval_request_types t \
            ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
         WHERE r.tenant_id = $1 AND r.requester_membership_id = $2",
        found!(),
        " GROUP BY r.status"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(found.text())
    .bind(found.number())
    .bind(found.people())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("count my requests"))?;
    tx.commit().await?;
    crate::counts::RequestStatusCounts::of(rows)
}

/// [`list_mine`], only those that fit `filter`.
pub async fn list_mine_of(
    engine: &Approvals,
    caller: &Caller<'_>,
    filter: &MyRequestsFilter,
    page: &PageRequest,
) -> Result<RequestPage, AppError> {
    let after = page.cursor.as_deref().map(cursor::decode).transpose()?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let found = Found::by(engine, &mut tx, filter.q.as_deref()).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " FROM approval_requests r JOIN approval_request_types t \
            ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
          WHERE r.tenant_id = $1 AND r.requester_membership_id = $2",
        found!(),
        " AND ($6::timestamptz IS NULL OR (r.created_at, r.id) < ($6, $7)) \
            AND ($9::text[] IS NULL OR r.status = ANY($9)) \
          ORDER BY r.created_at DESC, r.id DESC LIMIT $8"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(found.text())
    .bind(found.number())
    .bind(found.people())
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .bind(filter.statuses())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list my requests"))?;
    let mut requests = request_page(&rows, page.limit)?;
    crate::names::fill(engine, &mut tx, &mut requests.items, &mut []).await?;
    crate::shares::band(engine, &mut tx, caller, &mut requests.items).await?;
    tx.commit().await?;
    Ok(requests)
}

/// Requests waiting for the caller: assigned to him, to someone who delegated to him today, or to a
/// role he holds — never his own or about himself. Oldest first.
pub async fn inbox(
    engine: &Approvals,
    caller: &Caller<'_>,
    page: &PageRequest,
) -> Result<RequestPage, AppError> {
    let after = page.cursor.as_deref().map(cursor::decode).transpose()?;
    let today = saudi_date(engine.now());
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " FROM approval_requests r JOIN approval_request_types t \
            ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
          WHERE ",
        waiting_for_membership!(),
        " AND ($4::timestamptz IS NULL OR (r.created_at, r.id) > ($4, $5)) \
          ORDER BY r.created_at, r.id LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(today)
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list inbox"))?;
    let mut requests = request_page(&rows, page.limit)?;
    let waiting = rows.iter().map(|_| true);
    fill_refusals(
        engine,
        &mut tx,
        caller,
        requests.items.iter_mut(),
        &rows,
        waiting,
    )
    .await?;
    crate::names::fill(engine, &mut tx, &mut requests.items, &mut []).await?;
    crate::shares::band(engine, &mut tx, caller, &mut requests.items).await?;
    tx.commit().await?;
    Ok(requests)
}

/// Says on the requests that wait for the caller (`waiting`, by row) why he may not approve them or not decide them with others.
pub(crate) async fn fill_refusals<'a>(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    views: impl Iterator<Item = &'a mut ApprovalRequest>,
    rows: &[sqlx::postgres::PgRow],
    waiting: impl Iterator<Item = bool>,
) -> Result<(), AppError> {
    let me = caller.principal.membership_id;
    let mut alone = crate::bulk::Alone::default();
    for ((view, row), waiting) in views.zip(rows).zip(waiting) {
        if !waiting {
            continue;
        }
        let request = engine::to_row(row)?;
        view.bulk_refusal = alone.refusal(tx, &request).await?;
        view.approve_refusal =
            crate::stand_in::approve_refusal(engine, tx, &request, me, true).await?;
    }
    Ok(())
}

/// How many requests wait for one user (the [`inbox`] rule) and how many of them are past the
/// due time of their active step (Today board, card T-0119).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WaitingCounts {
    pub pending: i64,
    pub overdue: i64,
}

/// [`WaitingCounts`] of `membership_id` at `now`, in the caller's transaction (no permission
/// check: a user may always count his own inbox).
pub async fn waiting_counts(
    tx: &mut TenantTx,
    membership_id: Uuid,
    now: DateTime<Utc>,
) -> Result<WaitingCounts, AppError> {
    let (pending, overdue): (i64, i64) = sqlx::query_as(concat!(
        "SELECT count(*), count(*) FILTER (WHERE r.step_due_at < $4) FROM approval_requests r WHERE ",
        waiting_for_membership!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .bind(saudi_date(now))
    .bind(now)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count waiting requests"))?;
    Ok(WaitingCounts { pending, overdue })
}

/// A request about one person that is not decided yet (T-0210, the first page of his file). No facts
/// and no answers: the request itself is opened through [`get`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRequest {
    pub id: Uuid,
    pub request_type_code: String,
    pub type_name_ar: String,
    pub type_name_en: String,
    pub status: RequestStatus,
    pub submitted_at: DateTime<Utc>,
    pub step_due_at: Option<DateTime<Utc>>,
    /// Who decides now; for a RETURNED request its requester, who must send it again.
    pub waits_for_membership_id: Option<Uuid>,
    /// Or the role whose members decide.
    pub waits_for_role_code: Option<String>,
}

/// The requests about the person `subject` that still wait, oldest first, at most `limit`. Needs
/// `approvals.request.read` covering him, like opening one of them. `refs` are his employee id and,
/// for requests from before the people module, his membership. A payroll run is never about one person:
/// its subject is only who sent it.
pub async fn open_about(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    subject: &Subject,
    refs: &[Uuid],
    limit: i64,
) -> Result<Vec<OpenRequest>, AppError> {
    crate::require_module_access(tx, caller).await?;
    let target = Target::Subject(subject.clone());
    caller.require_for(tx, REQUEST_READ, &target).await?;
    // Of himself he does not see what he is not told of.
    let me = caller.principal.membership_id;
    let own = subject.membership_id == Some(me) || refs.contains(&me);
    let rows = sqlx::query(
        "SELECT r.id, t.code, t.name_ar, t.name_en, r.status, r.submitted_at, r.step_due_at, \
           r.requester_membership_id, r.assignee_membership_id, r.assignee_role_code \
         FROM approval_requests r JOIN approval_request_types t \
           ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
         WHERE r.tenant_id = $1 AND r.subject_ref = ANY($2) \
           AND r.status IN ('IN_APPROVAL', 'RETURNED') AND t.code <> ALL($4) \
           AND NOT ($5 AND t.code = ANY($6)) \
         ORDER BY r.submitted_at, r.id LIMIT $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(refs)
    .bind(limit)
    .bind(ABOUT_A_MONTH)
    .bind(own)
    .bind(crate::kinds::untold_codes())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list open requests about a person"))?;
    rows.iter()
        .map(to_open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode open request"))
}

fn to_open(row: &sqlx::postgres::PgRow) -> Result<OpenRequest, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let status = RequestStatus::from_db(&status);
    let returned = status == RequestStatus::Returned;
    let requester: Uuid = row.try_get("requester_membership_id")?;
    let assignee: Option<Uuid> = row.try_get("assignee_membership_id")?;
    let role: Option<String> = row.try_get("assignee_role_code")?;
    Ok(OpenRequest {
        id: row.try_get("id")?,
        request_type_code: row.try_get("code")?,
        type_name_ar: row.try_get("name_ar")?,
        type_name_en: row.try_get("name_en")?,
        status,
        submitted_at: row.try_get("submitted_at")?,
        step_due_at: row.try_get("step_due_at")?,
        waits_for_membership_id: if returned { Some(requester) } else { assignee },
        waits_for_role_code: role.filter(|_| !returned),
    })
}

/// A request whose active step is past its due time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverdueRequest {
    pub request_id: Uuid,
    /// The person the request is about (an employee id, or a membership for old requests).
    pub subject_ref: Uuid,
    /// He must not learn of it (`subject_told` of its kind): what is shown of it names nobody (T-0299).
    pub untold: bool,
    /// The Saudi civil date the step was due.
    pub due_date: chrono::NaiveDate,
}

/// Every request of the tenant still IN_APPROVAL whose active step was due before `now`, oldest
/// due first (at most 1000; Today-board alerts, card T-0119).
pub async fn overdue(
    tx: &mut TenantTx,
    now: DateTime<Utc>,
) -> Result<Vec<OverdueRequest>, AppError> {
    let rows: Vec<(Uuid, Uuid, DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT r.id, r.subject_ref, r.step_due_at, t.code = ANY($3) FROM approval_requests r \
         JOIN approval_request_types t ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
         WHERE r.tenant_id = $1 AND r.status = 'IN_APPROVAL' AND r.step_due_at < $2 \
         ORDER BY r.step_due_at, r.id LIMIT 1000",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(now)
    .bind(crate::kinds::untold_codes())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list overdue requests"))?;
    Ok(rows
        .into_iter()
        .map(|(request_id, subject_ref, due, untold)| OverdueRequest {
            request_id,
            subject_ref,
            untold,
            due_date: saudi_date(due),
        })
        .collect())
}

/// A request that has been waiting since it was submitted (daily alert scan, card T-0130).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingRequest {
    pub request_id: Uuid,
    pub request_type_code: String,
    /// The employee the request is about (`None`: a subject that is not an employee).
    pub employee_id: Option<Uuid>,
    /// The user of that person when the request was sent, and whether he may know of it (`subject_told` of its kind).
    pub subject_membership: Option<Uuid>,
    pub subject_told: bool,
    /// Whom or what the notice names (T-0191: a payroll run names no person).
    pub about: crate::notices::NoticeSubject,
    /// Activation number of the active step (a reassigned step is a new activation).
    pub activation: i32,
    pub submitted_at: DateTime<Utc>,
    /// Who may decide it now: the assigned person, or the members holding the assigned role
    /// company-wide; never the requester or the subject.
    pub approvers: Vec<Uuid>,
}

/// Every request of the tenant still IN_APPROVAL that was submitted before `submitted_before`,
/// oldest first (at most 1000). In the caller's transaction; no permission check (jobs).
pub async fn waiting_since(
    tx: &mut TenantTx,
    submitted_before: DateTime<Utc>,
) -> Result<Vec<WaitingRequest>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " FROM approval_requests r JOIN approval_request_types t \
           ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
         WHERE r.tenant_id = $1 AND r.status = 'IN_APPROVAL' AND r.submitted_at < $2 \
         ORDER BY r.submitted_at, r.id LIMIT 1000"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(submitted_before)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list waiting requests"))?;
    let mut waiting = Vec::with_capacity(rows.len());
    for row in &rows {
        let request = engine::to_row(row)?;
        let approvers = match &request.assignee {
            Some(assignee) => crate::notices::approvers(tx, &request, assignee).await?,
            None => Vec::new(),
        };
        waiting.push(WaitingRequest {
            request_id: request.id,
            request_type_code: request.type_code.clone(),
            employee_id: crate::notices::employee_of(&request),
            subject_membership: request.subject_membership,
            subject_told: crate::notices::may_know(&request),
            about: crate::notices::subject_of(tx, &request).await?,
            activation: request.activation,
            submitted_at: request.submitted_at,
            approvers,
        });
    }
    Ok(waiting)
}

/// Whom each of the requests `ids` waits for (T-0202): the people told that its active step is theirs,
/// or the requester of a RETURNED one. A request that waits for nobody, and an unknown id, is
/// missing. In the caller's transaction; no permission check.
pub async fn waiting_for(
    tx: &mut TenantTx,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Uuid>>, AppError> {
    type Row = (Uuid, bool, Uuid, Option<Uuid>, Option<Uuid>, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, status = 'RETURNED', requester_membership_id, subject_membership_id, \
                assignee_membership_id, assignee_role_code FROM approval_requests \
         WHERE tenant_id = $1 AND id = ANY($2) AND status IN ('IN_APPROVAL', 'RETURNED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read whom requests wait for"))?;
    let codes: Vec<String> = rows.iter().filter_map(|row| row.5.clone()).collect();
    let roles = crate::notices::role_members(tx, &codes).await?;
    let mut waiting = HashMap::new();
    for (id, returned, requester, subject, member, role) in rows {
        let mut members = match (returned, member, role) {
            (true, _, _) => vec![requester],
            (false, Some(member), _) => vec![member],
            (false, None, Some(role)) => roles.get(&role).cloned().unwrap_or_default(),
            (false, None, None) => Vec::new(),
        };
        // Requester and subject never decide (spec §6).
        members.retain(|m| returned || (*m != requester && Some(*m) != subject));
        if !members.is_empty() {
            waiting.insert(id, members);
        }
    }
    Ok(waiting)
}

/// Every history row an actor wrote, newest first (spec §12 "history per actor"). Your own: no
/// permission needed; anyone else's: `approvals.request.read` for the whole company.
pub async fn history_by_actor(
    engine: &Approvals,
    caller: &Caller<'_>,
    actor: Option<Uuid>,
    page: &PageRequest,
) -> Result<HistoryPage, AppError> {
    let after = page.cursor.as_deref().map(cursor::decode).transpose()?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let actor = actor.unwrap_or(caller.principal.membership_id);
    if actor != caller.principal.membership_id {
        caller.require(&mut tx, REQUEST_READ).await?;
    }
    let rows = sqlx::query(concat!(
        "SELECT ",
        history_columns!(),
        " FROM approval_history WHERE tenant_id = $1 AND actor_membership_id = $2 \
            AND ($3::timestamptz IS NULL OR (occurred_at, id) < ($3, $4)) \
          ORDER BY occurred_at DESC, id DESC LIMIT $5"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(actor)
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list history by actor"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > limit;
    let mut items = rows
        .iter()
        .take(limit)
        .map(to_entry)
        .collect::<Result<Vec<_>, _>>()?;
    crate::names::fill(engine, &mut tx, &mut [], &mut items).await?;
    tx.commit().await?;
    let last = items
        .last()
        .map(|entry| (entry.occurred_at.as_datetime(), entry.id));
    Ok(HistoryPage {
        page: cursor::page_info(has_more, last)?,
        items,
    })
}

// --- helpers --------------------------------------------------------------------------------------

/// May `principal` decide the active step now? `Some(None)` = as the assignee / role member,
/// `Some(Some(x))` = as x's delegate, `None` = no. The requester and the subject never may.
async fn authority(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    principal: &Principal,
    now: DateTime<Utc>,
) -> Result<Option<Option<Uuid>>, AppError> {
    let me = principal.membership_id;
    let parties = Parties {
        requester: request.requester,
        subject_ref: request.subject_ref,
        subject_membership: request.subject_membership,
        managers: Vec::new(),
    };
    if request.status != RequestStatus::InApproval || parties.is_excluded(me) {
        return Ok(None);
    }
    match &request.assignee {
        Some(Assignee::Member(assigned)) if *assigned == me => Ok(Some(None)),
        Some(Assignee::Member(assigned)) => {
            let delegated = engine::delegation_covers(
                tx,
                *assigned,
                me,
                request.request_type_id,
                saudi_date(now),
            )
            .await?;
            Ok(delegated.then_some(Some(*assigned)))
        }
        Some(Assignee::Role(code)) => {
            let subject = engine.org.subject(tx, request.subject_ref).await?;
            let holds = holds_role_for(tx, me, code, subject.as_ref()).await?;
            Ok(holds.then_some(None))
        }
        None => Ok(None),
    }
}

/// Does `member` hold `role_code` with a scope covering the subject (ALL, the subject's legal
/// entity, or TEAM when he is in the subject's manager chain)?
async fn holds_role_for(
    tx: &mut TenantTx,
    member: Uuid,
    role_code: &str,
    subject: Option<&Subject>,
) -> Result<bool, AppError> {
    let legal_entity = subject.and_then(|subject| subject.legal_entity_id);
    let is_manager = subject.is_some_and(|subject| subject.managers.contains(&member));
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM membership_roles mr JOIN user_memberships m \
           ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id AND m.status = 'active' \
         WHERE mr.tenant_id = $1 AND mr.membership_id = $2 AND mr.role_code = $3 \
           AND (mr.scope = 'ALL' OR (mr.scope = 'LEGAL_ENTITY' AND mr.scope_legal_entity_id = $4) \
                OR (mr.scope = 'TEAM' AND $5)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(member)
    .bind(role_code)
    .bind(legal_entity)
    .bind(is_manager)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check role holder"))
}

/// Was it `member`'s turn when the module of the record closed the request ([`cancel_by_module`], T-0290)? He had been asked, so he
/// still opens it and reads why it is over. The step is resolved as it would be today; never the requester or the subject, and
/// nobody of a later step. A request that its requester took back is not meant.
async fn waited_for(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
) -> Result<bool, AppError> {
    if request.status != RequestStatus::Cancelled || request.module.is_none() {
        return Ok(false);
    }
    let step: Option<i32> = sqlx::query_scalar(
        "SELECT step FROM approval_history WHERE tenant_id = $1 AND request_id = $2 AND event = 'CANCEL' \
           AND reason IS NOT NULL AND step IS NOT NULL ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the step a request was closed at"))?;
    let spec = step
        .and_then(|step| usize::try_from(step - 1).ok())
        .and_then(|index| request.steps.get(index));
    let Some(spec) = spec else {
        return Ok(false);
    };
    let parties = engine::parties(
        engine,
        tx,
        request.requester,
        request.subject_ref,
        request.subject_membership,
    )
    .await?;
    if parties.is_excluded(member) {
        return Ok(false);
    }
    match engine::resolve(engine, tx, &parties, spec).await?.assignee {
        Assignee::Member(assigned) => Ok(assigned == member),
        Assignee::Role(code) => {
            let subject = engine.org.subject(tx, request.subject_ref).await?;
            holds_role_for(tx, member, &code, subject.as_ref()).await
        }
    }
}

/// Did `member` decide on the request, or did a step pass through him? He then keeps seeing it with its
/// answers and amounts. Whoever only reminded the approver did not take part (T-0236), nor did a chosen
/// person whom the system names because he could not take the step.
async fn acted_on(tx: &mut TenantTx, request_id: Uuid, member: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM approval_history WHERE tenant_id = $1 AND request_id = $2 AND event <> 'REMIND' \
           AND (actor_membership_id = $3 OR to_membership_id = $3 \
                OR (on_behalf_of_membership_id = $3 AND actor_membership_id IS NOT NULL)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_id)
    .bind(member)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check history actor"))
}

pub(crate) async fn subject_target(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
) -> Result<Target, AppError> {
    let subject = engine
        .org
        .subject(tx, request.subject_ref)
        .await?
        .unwrap_or(Subject {
            membership_id: request.subject_membership,
            legal_entity_id: None,
            org_units: Vec::new(),
            managers: Vec::new(),
        });
    Ok(Target::Subject(subject))
}

/// Present and not empty (`null` and `{}` count as absent).
fn given(value: Option<&Value>) -> bool {
    value.is_some_and(|value| {
        !value.is_null() && value.as_object().is_none_or(|map| !map.is_empty())
    })
}

/// What a submit takes from the form.
#[derive(Default)]
struct FormAnswers {
    facts: Facts,
    form_version: Option<i32>,
    answers: Option<Value>,
    /// File answers (field key, file id), to be taken over once the request has an id.
    files: Vec<(String, Uuid)>,
}

impl FormAnswers {
    /// No form, or none of its fields answered.
    fn facts_only(facts: Facts) -> Self {
        FormAnswers {
            facts,
            ..FormAnswers::default()
        }
    }
}

/// The facts, the form version and the stored answers of a submit (T-0147). A type without a
/// published form takes no answers. A company-defined type with a form takes no `facts`: its
/// condition facts are the scalar answers (D8). A built-in module that submits without answers keeps
/// exactly its old behaviour.
async fn facts_and_answers(
    engine: &Approvals,
    tx: &mut TenantTx,
    request_type: &RequestType,
    input: &SubmitRequest,
    subject: Option<&Subject>,
    today: chrono::NaiveDate,
) -> Result<FormAnswers, AppError> {
    let Some(version) = request_type.published_form_version else {
        if given(input.answers.as_ref()) {
            return Err(AppError::validation(vec![field_error(
                "answers",
                "NOT_ALLOWED",
            )]));
        }
        return Ok(FormAnswers::facts_only(facts_of(input.facts.as_ref())?));
    };
    let custom = request_type.module.is_none();
    if !custom && input.answers.is_none() {
        return Ok(FormAnswers::facts_only(facts_of(input.facts.as_ref())?));
    }
    if custom && given(input.facts.as_ref()) {
        return Err(AppError::validation(vec![field_error(
            "facts",
            "NOT_ALLOWED",
        )]));
    }
    let fields = crate::designer::fields_of(tx, request_type.id, version).await?;
    let answers = crate::form::validate_answers(&fields, input.answers.as_ref(), today)
        .map_err(AppError::validation)?;
    check_employee_answers(engine, tx, &answers, subject).await?;
    let mut facts = if custom {
        Facts::new()
    } else {
        facts_of(input.facts.as_ref())?
    };
    facts.extend(answers.facts);
    validate_facts(&facts)?;
    Ok(FormAnswers {
        facts,
        form_version: Some(version),
        answers: Some(Value::Object(answers.values)),
        files: answers.files,
    })
}

/// EMPLOYEE answers: an employee of this company, inside the field's scope.
async fn check_employee_answers(
    engine: &Approvals,
    tx: &mut TenantTx,
    answers: &crate::form::Answers,
    subject: Option<&Subject>,
) -> Result<(), AppError> {
    let mut problems = Vec::new();
    for (key, id, scope) in &answers.employees {
        let target = engine.org.subject(tx, *id).await?;
        let ok = match (target, scope) {
            (None, _) => false,
            (Some(_), EmployeeScope::Anyone) => true,
            (Some(target), EmployeeScope::Team) => subject
                .and_then(|subject| subject.membership_id)
                .is_some_and(|member| target.managers.contains(&member)),
            (Some(target), EmployeeScope::SameUnit) => subject
                .and_then(|subject| subject.org_units.first())
                .is_some_and(|unit| target.org_units.first() == Some(unit)),
        };
        if !ok {
            problems.push(field_error(format!("answers.{key}"), "NOT_FOUND"));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

fn facts_of(value: Option<&Value>) -> Result<Facts, AppError> {
    let facts = match value {
        None | Some(Value::Null) => Facts::new(),
        Some(Value::Object(facts)) => facts.clone(),
        Some(_) => {
            return Err(AppError::validation(vec![field_error(
                "facts",
                "INVALID_VALUE",
            )]));
        }
    };
    validate_facts(&facts)?;
    Ok(facts)
}

pub(crate) fn comment_of(comment: Option<&str>) -> Result<Option<String>, AppError> {
    let comment = comment.map(str::trim).filter(|comment| !comment.is_empty());
    if comment.is_some_and(|comment| comment.chars().count() > MAX_COMMENT) {
        return Err(AppError::validation(vec![field_error(
            "comment", "TOO_LONG",
        )]));
    }
    Ok(comment.map(str::to_owned))
}

fn steps_json(steps: &[StepSpec]) -> Result<Value, AppError> {
    serde_json::to_value(steps).map_err(|_| AppError::internal())
}

fn history(
    request_id: Uuid,
    round: i32,
    step: Option<i32>,
    event: HistoryEvent,
    actor: Option<Uuid>,
    comment: Option<String>,
) -> History {
    History {
        request_id,
        round,
        step,
        event,
        actor,
        on_behalf_of: None,
        to: None,
        reason: None,
        comment,
    }
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    after: Value,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before: None,
            after: Some(after),
        },
    )
    .await
    .map(|_| ())
}

pub(crate) fn request_page(
    rows: &[sqlx::postgres::PgRow],
    limit: u32,
) -> Result<RequestPage, AppError> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > limit;
    let requests = rows
        .iter()
        .take(limit)
        .map(engine::to_row)
        .collect::<Result<Vec<_>, _>>()?;
    let last = requests
        .last()
        .map(|request| (request.created_at, request.id));
    Ok(RequestPage {
        items: requests.iter().map(to_api).collect(),
        page: cursor::page_info(has_more, last)?,
    })
}

pub(crate) fn to_api(request: &RequestRow) -> ApprovalRequest {
    let (member, role) = request
        .assignee
        .as_ref()
        .map(engine::split)
        .unwrap_or((None, None));
    ApprovalRequest {
        id: request.id,
        request_type_id: request.request_type_id,
        request_type_code: request.type_code.clone(),
        requester_membership_id: request.requester,
        subject_ref: request.subject_ref,
        entity_ref: request.entity_ref,
        facts: Value::Object(request.facts.clone()),
        status: request.status,
        round: request.round,
        chain_id: request.chain_id,
        chain_version: request.chain_version,
        current_step: request.current_step,
        assignee_membership_id: member,
        assignee_role_code: role,
        activation: request.activation,
        step_due_at: request.step_due_at.map(Timestamp::from),
        submitted_at: Timestamp::from(request.submitted_at),
        decided_at: request.decided_at.map(Timestamp::from),
        requester: None,
        subject: None,
        assignee: None,
        form_version: request.form_version,
        taken_back_at: None,
        approve_refusal: None,
        bulk_refusal: None,
        attachment_count: 0,
    }
}

/// [`to_api`] with the names filled (the caller may see the request) and a share of a wage as the caller may
/// see it ([`crate::shares`]).
pub(crate) async fn named(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request: &RequestRow,
) -> Result<ApprovalRequest, AppError> {
    let mut view = to_api(request);
    crate::names::fill(engine, tx, std::slice::from_mut(&mut view), &mut []).await?;
    crate::shares::band(engine, tx, caller, std::slice::from_mut(&mut view)).await?;
    Ok(view)
}

fn to_entry(row: &sqlx::postgres::PgRow) -> Result<HistoryEntry, AppError> {
    let read = || -> Result<HistoryEntry, sqlx::Error> {
        let event: String = row.try_get("event")?;
        let occurred_at: DateTime<Utc> = row.try_get("occurred_at")?;
        let actor_membership_id = row.try_get("actor_membership_id")?;
        let on_behalf_of_membership_id = row.try_get("on_behalf_of_membership_id")?;
        let reason: Option<String> = row.try_get("reason")?;
        Ok(HistoryEntry {
            id: row.try_get("id")?,
            request_id: row.try_get("request_id")?,
            round: row.try_get("round")?,
            step: row.try_get("step")?,
            event: HistoryEvent::from_db(&event),
            acted_as: ActedAs::of(
                actor_membership_id,
                on_behalf_of_membership_id,
                reason.as_deref(),
            ),
            actor_membership_id,
            on_behalf_of_membership_id,
            to_membership_id: row.try_get("to_membership_id")?,
            to_role_code: row.try_get("to_role_code")?,
            reason,
            comment: row.try_get("comment")?,
            occurred_at: Timestamp::from(occurred_at),
            actor: None,
            on_behalf_of: None,
            to: None,
        })
    };
    read().map_err(query_failed("read history row"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_row_says_in_what_capacity_it_was_written() {
        let (me, other) = (Some(Uuid::now_v7()), Some(Uuid::now_v7()));
        for (actor, on_behalf_of, reason, expected) in [
            (me, None, None, ActedAs::Own),
            (me, other, None, ActedAs::Delegate),
            (me, other, Some("in_place"), ActedAs::InPlace),
            // Nobody in the role could decide: there is no approver to name.
            (me, None, Some("in_place"), ActedAs::InPlace),
            (me, other, Some("handed_over"), ActedAs::InPlace),
            // Cancelled by the module of its record (`cancel_by_module`): for a person, or by itself.
            (me, None, Some("shift_removed"), ActedAs::Own),
            (None, None, Some("shift_removed"), ActedAs::System),
            (None, None, Some("auto_approved"), ActedAs::System),
            (None, None, Some("timeout"), ActedAs::System),
            (None, None, None, ActedAs::System),
        ] {
            assert_eq!(ActedAs::of(actor, on_behalf_of, reason), expected);
        }
        assert_eq!(serde_json::to_value(ActedAs::Own).unwrap(), "SELF");
        assert_eq!(serde_json::to_value(ActedAs::InPlace).unwrap(), "IN_PLACE");
    }
}
