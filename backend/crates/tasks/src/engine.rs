//! The rule engine and the proof matcher (spec 11 §11.3 engine (1)–(2)): the job [`APPLY_JOB`]
//! receives every subscribed outbox event and
//! - `request.approved` → the catalog events it is (REQUEST_APPROVED always; LEAVE / LOAN /
//!   LETTER_APPROVED by owning module, from the request kind descriptors) → every enabled matching
//!   rule creates its task lines **idempotently** (unique rule + source + line: a re-delivered event creates nothing); and it
//!   proves manual tasks linked to that request (REQUEST · APPROVED);
//! - `request.rejected` / `request.cancelled` → the open automatic tasks of that source are
//!   CANCELLED (SOURCE_CANCELLED) and their assignees told;
//! - [`RECORD_STATE_CHANGED`] `{record_type, record_id, state, cancelled}` (published by the owning
//!   modules, card part A3) → RECORD tasks of that record waiting for that state close as PROVEN;
//!   `cancelled: true` cancels the record's open automatic tasks. For a REQUEST it says that what was
//!   approved is taken back: every open automatic task made from that request is cancelled, also one
//!   linked to another record or to none. It proves nothing, because the approval itself stays
//!   APPROVED; only `request.approved` proves a task linked to a request (T-0223);
//!   A payroll run that reaches LOCKED is also the catalog event PAYROLL_RUN_LOCKED (T-0150): the rules open
//!   the task to pay it, and the state PAID proves it. A run that opens again after it was PAID comes with
//!   its own `source_ref`, so it gets a new task, about the one employee it names;
//!   A settlement that says [`EXIT_CONFIRMED`] is the catalog event EOS_CASE_OPENED (T-0258): the ONE exit
//!   plan that fits the leaver opens its tasks, with the exit case as their source;
//!   A violation that says TO_TELL is the catalog event VIOLATION_TO_TELL (T-0327): HR gets the task to tell the employee, and TOLD
//!   proves it;
//! - [`TASK_CLOSED`] (published by the close of a rule's task, T-0199) → the receivers of the result are
//!   told, then the lines that come after this one open, when their condition holds for the request,
//!   the employee and the result. They are read from the run's own plan, so editing a rule changes
//!   nothing that is running, and each line is decided once.
//!
//! The engine only writes tasks; it never changes the record, a payroll run, a loan or an
//! end-of-service case. Payloads carry ids and codes only.

use approvals::condition::{Condition, Facts};
use approvals::org::OrgDirectory;
use approvals::requests::RequestStatus;
use chrono::{DateTime, Datelike, Utc};
use db::TenantTx;
use jobs::{BoxFuture, EventType, JobContext, JobFailure, JobHandler, JobKind};
use kernel::{AppError, Clock};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

use crate::actions::close;
use crate::exit_plans::EXIT_EVENT;
use crate::model::{
    TaskAssigneeKind, TaskAssigneeSpec, TaskClosure, TaskDueKind, TaskEventKind, TaskPriority,
    TaskProofMode, TaskRecordLink, TaskRecordType, TaskRuleLine, TaskRuleMismatch,
    TaskRuleStepNote, TaskRuleStepOutcome, TaskState,
};
use crate::query_failed;
use crate::rules::{EventDef, RuleRow, event_def};
use crate::runs::{self, Plan, Run};
use crate::store::{self, NewTask, TaskRow};
use crate::tasks::company_day;
use crate::time::add_days;

/// The job every subscribed event is fanned out to.
pub const APPLY_JOB: JobKind = JobKind::from_static("tasks.rule.apply");
/// A record reached a state (published by the owning module in the same transaction; A3).
pub const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");
/// The state of an end-of-service settlement that says: its exit case was confirmed (published by the
/// eos module with `source_ref` = the exit case and `employee_id` = the leaver; T-0258). The exit plan
/// that fits the leaver opens its tasks, once per case; the same record with `cancelled: true` and that
/// `source_ref` ends the open ones.
pub const EXIT_CONFIRMED: &str = "EXIT_CONFIRMED";
/// A rule's task closed as done (published by this crate in the same transaction; T-0199).
pub const TASK_CLOSED: EventType = EventType::from_static("task.closed");
/// The catalog event of a violation the employee was not told of yet (published by the discipline module, T-0327). Somebody else than
/// himself gets the task ([`teller`]); in a role he shares it is kept from him ([`crate::reach::kept_from`]).
const TELL_EVENT: &str = "VIOLATION_TO_TELL";
/// Who may be told one result (CHECK of migration 0045).
const RECEIVERS_MAX: usize = 200;

#[derive(Debug, Deserialize)]
struct Payload {
    event_type: String,
    event: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct RequestEvent {
    request_id: Uuid,
    #[serde(default)]
    request_type_code: Option<String>,
    module: Option<String>,
    entity_ref: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
struct ClosedEvent {
    task_id: Uuid,
}

#[derive(Debug, Deserialize)]
struct StateEvent {
    record_type: String,
    record_id: Uuid,
    state: String,
    #[serde(default)]
    cancelled: bool,
    /// For the condition of a rule.
    #[serde(default)]
    legal_entity_id: Option<Uuid>,
    /// The one employee the event is about.
    #[serde(default)]
    employee_id: Option<Uuid>,
    /// Tells a later event of the same record and state from the first one; the record itself when left out.
    #[serde(default)]
    source_ref: Option<Uuid>,
}

/// The state that closes the task of [`TELL_EVENT`].
const TOLD: &str = "TOLD";

/// What one event did (tests).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Applied {
    pub created: u32,
    pub proven: u32,
    pub cancelled: u32,
}

/// The [`APPLY_JOB`] handler (registered and subscribed in `bins/worker`).
#[derive(Clone)]
pub struct ApplyHandler {
    pub clock: Arc<dyn Clock>,
}

impl ApplyHandler {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        ApplyHandler { clock }
    }
}

impl JobHandler for ApplyHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { apply(job, self.clock.now()).await.map(|_| ()) })
    }
}

fn failed(error: AppError) -> JobFailure {
    tracing::error!(code = ?error.code, "task rule job failed");
    JobFailure::retry("tasks rule engine failed")
}

/// Applies one event at `now` (see the module docs). Idempotent.
pub async fn apply(job: &JobContext, now: DateTime<Utc>) -> Result<Applied, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let mut tx = job.begin().await?;
    let applied = match payload.event_type.as_str() {
        "request.approved" => {
            let event: RequestEvent = serde_json::from_value(payload.event)
                .map_err(|_| JobFailure::permanent("request event does not match"))?;
            on_request_approved(&mut tx, &event, now)
                .await
                .map_err(failed)?
        }
        "request.rejected" | "request.cancelled" => {
            let event: RequestEvent = serde_json::from_value(payload.event)
                .map_err(|_| JobFailure::permanent("request event does not match"))?;
            let mut applied = cancel_source(&mut tx, Some(event.request_id), None, now)
                .await
                .map_err(failed)?;
            let code = event.request_type_code.as_deref();
            if let Some(link) = request_record(code, event.module.as_deref(), event.entity_ref) {
                applied.cancelled += cancel_source(&mut tx, None, Some(link), now)
                    .await
                    .map_err(failed)?
                    .cancelled;
            }
            applied
        }
        "record.state_changed" => {
            let event: StateEvent = serde_json::from_value(payload.event)
                .map_err(|_| JobFailure::permanent("state event does not match"))?;
            let Some(record_type) = TaskRecordType::from_db(&event.record_type) else {
                return Ok(Applied::default());
            };
            let link = TaskRecordLink {
                record_type,
                id: event.record_id,
            };
            let request = matches!(link.record_type, TaskRecordType::Request);
            let mut applied = if request {
                Applied::default()
            } else {
                prove(&mut tx, link, &event.state, now)
                    .await
                    .map_err(failed)?
            };
            if event.cancelled {
                // A request is its own source; another record may name the source of its tasks (an exit
                // case, whose tasks hang on its settlement).
                let source = if request {
                    Some(event.record_id)
                } else {
                    event.source_ref
                };
                applied.cancelled += cancel_source(&mut tx, source, Some(link), now)
                    .await
                    .map_err(failed)?
                    .cancelled;
            }
            if let Some(code) = record_event(link.record_type, &event.state) {
                applied.created += on_record_event(&mut tx, code, link, &event, now)
                    .await
                    .map_err(failed)?;
            }
            applied
        }
        "task.closed" => {
            let event: ClosedEvent = serde_json::from_value(payload.event)
                .map_err(|_| JobFailure::permanent("task event does not match"))?;
            on_task_closed(&mut tx, event.task_id, now)
                .await
                .map_err(failed)?
        }
        _ => Applied::default(),
    };
    tx.commit().await?;
    Ok(applied)
}

/// The record a request is about: the record type of its built-in kind, which may have none (a business trip is no payroll run,
/// q1128-2); of a type that is not built in, the one of its module.
fn request_record(
    code: Option<&str>,
    module: Option<&str>,
    entity: Option<Uuid>,
) -> Option<TaskRecordLink> {
    match code.and_then(approvals::kinds::kind) {
        Some(kind) if kind.record_type.is_none() => None,
        _ => module_record(module, entity),
    }
}

/// The record a module's request is about (leave request, loan, letter, …): the record type of the
/// module's request kinds (`approvals::kinds`, T-0234).
fn module_record(module: Option<&str>, entity: Option<Uuid>) -> Option<TaskRecordLink> {
    let record_type = approvals::kinds::of_module(module?)
        .find_map(|kind| kind.record_type)
        .and_then(TaskRecordType::from_db)?;
    Some(TaskRecordLink {
        record_type,
        id: entity?,
    })
}

/// The catalog event every approved request fires.
const EVERY_REQUEST_EVENT: &str = "REQUEST_APPROVED";

/// The catalog events an approved request fires, with the module its type must belong to (`None` =
/// every request): REQUEST_APPROVED, then the task event of each built-in kind, each once.
fn request_event_owners() -> impl Iterator<Item = (&'static str, Option<&'static str>)> {
    let mut seen: Vec<&'static str> = Vec::new();
    let kinds = approvals::kinds::REQUEST_KINDS
        .iter()
        .filter_map(move |kind| {
            let code = kind.task_event?.code;
            if seen.contains(&code) {
                return None;
            }
            seen.push(code);
            Some((code, Some(kind.module)))
        });
    std::iter::once((EVERY_REQUEST_EVENT, None)).chain(kinds)
}

/// The catalog events of an approved request whose type belongs to `module`.
pub(crate) fn request_events(module: Option<&str>) -> Vec<&'static str> {
    request_event_owners()
        .filter(|(_, owner)| owner.is_none() || *owner == module)
        .map(|(code, _)| code)
        .collect()
}

/// The module whose requests fire `event` (`Some(None)` = every request); `None` = not an event of a
/// request.
pub(crate) fn module_of_event(event: &str) -> Option<Option<&'static str>> {
    request_event_owners()
        .find(|(code, _)| *code == event)
        .map(|(_, owner)| owner)
}

/// The catalog event that a record state fires, if any.
fn record_event(record_type: TaskRecordType, state: &str) -> Option<&'static str> {
    match (record_type, state) {
        (TaskRecordType::PayrollRun, "LOCKED") => Some("PAYROLL_RUN_LOCKED"),
        (TaskRecordType::EosSettlement, EXIT_CONFIRMED) => Some(EXIT_EVENT),
        (TaskRecordType::Violation, "TO_TELL") => Some(TELL_EVENT),
        _ => None,
    }
}

/// The rules that act on a record event. An exit runs ONE plan, the one that fits the leaver
/// ([`crate::exit_plans`]); every other event runs each enabled rule of its code.
async fn rules_of_record_event(
    tx: &mut TenantTx,
    code: &str,
    event: &StateEvent,
    today: chrono::NaiveDate,
) -> Result<Vec<RuleRow>, AppError> {
    if code != EXIT_EVENT {
        return crate::rules::enabled_rules(tx, code).await;
    }
    let Some(employee) = event.employee_id else {
        return Ok(Vec::new());
    };
    Ok(crate::exit_plans::rule_of_leaver(tx, employee, today)
        .await?
        .into_iter()
        .collect())
}

/// Opens the tasks of the rules on a record event. Returns the number of new tasks.
async fn on_record_event(
    tx: &mut TenantTx,
    code: &str,
    link: TaskRecordLink,
    event: &StateEvent,
    now: DateTime<Utc>,
) -> Result<u32, AppError> {
    let Some(def) = event_def(code) else {
        return Ok(0);
    };
    // Told or decided before this event was handled: nothing would close the task any more.
    if code == TELL_EVENT && !discipline::case::waits_for_telling(tx, link.id).await? {
        return Ok(0);
    }
    // A company that never opened its rules has the seeded ones too.
    crate::rules::ensure_seeded(tx).await?;
    let source_ref = event.source_ref.unwrap_or(link.id);
    let mut context = Context::of_record(tx, event, now).await?;
    if code == TELL_EVENT {
        context.untold = context.subject.as_ref().and_then(|s| s.membership_id);
    }
    let mut created = 0;
    for rule in rules_of_record_event(tx, code, event, context.today).await? {
        match context.verdict(&rule) {
            Verdict::Matches => {}
            Verdict::OtherType => continue,
            Verdict::Not(mismatch) => {
                runs::not_matched(tx, rule.id, code, source_ref, mismatch).await?;
                continue;
            }
        }
        let plan = plan_of(tx, &rule, def, Some(link)).await?;
        let Some(run) = runs::start(tx, rule.id, code, source_ref, plan).await? else {
            continue;
        };
        created += open_lines(tx, &run, def, &context, None, &Facts::new()).await?;
    }
    if code == TELL_EVENT && !has_task(tx, link, TOLD).await? {
        discipline::case::nobody_to_tell(tx, link.id, context.today).await?;
    }
    Ok(created)
}

/// Was a task ever opened that `state` of `link` proves?
async fn has_task(tx: &mut TenantTx, link: TaskRecordLink, state: &str) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tasks WHERE tenant_id = $1 AND record_type = $2 AND record_id = $3 AND proof_state = $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(link.record_type.db_value())
    .bind(link.id)
    .bind(state)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the task of a record"))
}

async fn on_request_approved(
    tx: &mut TenantTx,
    event: &RequestEvent,
    now: DateTime<Utc>,
) -> Result<Applied, AppError> {
    let mut applied = prove(
        tx,
        TaskRecordLink {
            record_type: TaskRecordType::Request,
            id: event.request_id,
        },
        "APPROVED",
        now,
    )
    .await?;
    let Some(facts) = approvals::requests::follow_up_facts(tx, event.request_id).await? else {
        return Ok(applied);
    };
    let context = Context::of(tx, &facts, now).await?;
    let rules = rules_of_request(tx, event.module.as_deref(), facts.chain_id).await?;
    for (def, rule) in rules {
        match context.verdict(&rule) {
            Verdict::Matches => {}
            // A rule for other request types has nothing to say about this one.
            Verdict::OtherType => continue,
            Verdict::Not(mismatch) => {
                runs::not_matched(tx, rule.id, def.code, event.request_id, mismatch).await?;
                continue;
            }
        }
        let record = record_of_request(def, event.request_id, event.entity_ref);
        let plan = plan_of(tx, &rule, def, record).await?;
        let Some(run) = runs::start(tx, rule.id, def.code, event.request_id, plan).await? else {
            continue;
        };
        applied.created += open_lines(tx, &run, def, &context, None, &Facts::new()).await?;
    }
    Ok(applied)
}

/// The enabled rules on the approval of a request whose type belongs to `module`, each with the event it
/// acts on: those of the type, then the tasks of its approval path `chain_id`
/// ([`crate::chain_tasks`]), which act on the approval of any request.
pub(crate) async fn rules_of_request(
    tx: &mut TenantTx,
    module: Option<&str>,
    chain_id: Uuid,
) -> Result<Vec<(&'static EventDef, RuleRow)>, AppError> {
    let mut found = Vec::new();
    for code in request_events(module) {
        let Some(def) = event_def(code) else {
            continue;
        };
        for rule in crate::rules::enabled_rules(tx, code).await? {
            found.push((def, rule));
        }
    }
    if let Some(def) = event_def(EVERY_REQUEST_EVENT)
        && let Some(rule) = crate::chain_tasks::rule_of(tx, chain_id).await?
    {
        found.push((def, rule));
    }
    Ok(found)
}

/// The record the tasks of an approved request link to: the request itself, or what it is about.
pub(crate) fn record_of_request(
    def: &EventDef,
    request_id: Uuid,
    entity_ref: Option<Uuid>,
) -> Option<TaskRecordLink> {
    match def.record_type {
        Some(TaskRecordType::Request) => Some(TaskRecordLink {
            record_type: TaskRecordType::Request,
            id: request_id,
        }),
        Some(record_type) => entity_ref.map(|id| TaskRecordLink { record_type, id }),
        None => None,
    }
}

/// What the rule lines need to know about the event.
pub(crate) struct Context {
    subject_employee_id: Option<Uuid>,
    subject: Option<access::Subject>,
    pub(crate) subject_name: Option<String>,
    legal_entity_id: Option<Uuid>,
    /// The person the request is about when he must not know of it (T-0299, T-0327).
    untold: Option<Uuid>,
    requester: Option<Uuid>,
    last_approver: Option<Uuid>,
    request_type_code: String,
    amount: Option<i64>,
    pub(crate) today: chrono::NaiveDate,
    /// What the conditions of the lines read.
    request_facts: Facts,
    employee_facts: Facts,
}

/// Does a rule act on this event?
pub(crate) enum Verdict {
    Matches,
    OtherType,
    Not(TaskRuleMismatch),
}

impl Context {
    pub(crate) async fn of(
        tx: &mut TenantTx,
        facts: &approvals::requests::FollowUpFacts,
        now: DateTime<Utc>,
    ) -> Result<Self, AppError> {
        let employee = people::directory::employee_facts(tx, facts.subject_ref).await?;
        let subject = match &employee {
            Some(employee) => people::directory::subject_of_employee(tx, employee.id).await?,
            None => None,
        };
        let subject_name = match &employee {
            Some(employee) => people::insights::employee_refs(tx, &[employee.id])
                .await?
                .into_iter()
                .next()
                .map(|r| r.full_name_ar),
            None => None,
        };
        let day = company_day(tx, now).await?;
        let employee_facts = people::directory::PeopleDirectory
            .facts(tx, facts.subject_ref, day.today)
            .await?;
        Ok(Context {
            subject_employee_id: employee.as_ref().map(|e| e.id),
            legal_entity_id: employee.as_ref().map(|e| e.legal_entity_id),
            untold: subject
                .as_ref()
                .and_then(|subject| subject.membership_id)
                .filter(|member| *member != facts.requester_membership_id && !facts.subject_told),
            subject,
            subject_name,
            requester: Some(facts.requester_membership_id),
            last_approver: facts.last_approver_membership_id,
            request_type_code: facts.request_type_code.clone(),
            amount: facts.amount,
            today: day.today,
            request_facts: facts.facts.clone(),
            employee_facts,
        })
    }

    /// An event of a record, without a request: nobody asked and nobody approved.
    async fn of_record(
        tx: &mut TenantTx,
        event: &StateEvent,
        now: DateTime<Utc>,
    ) -> Result<Self, AppError> {
        let mut context = Context {
            subject_employee_id: event.employee_id,
            subject: None,
            subject_name: None,
            legal_entity_id: event.legal_entity_id,
            untold: None,
            requester: None,
            last_approver: None,
            request_type_code: String::new(),
            amount: None,
            today: company_day(tx, now).await?.today,
            request_facts: Facts::new(),
            employee_facts: Facts::new(),
        };
        if let Some(employee) = event.employee_id {
            context.subject = people::directory::subject_of_employee(tx, employee).await?;
            context.subject_name = people::insights::employee_refs(tx, &[employee])
                .await?
                .into_iter()
                .next()
                .map(|r| r.full_name_ar);
        }
        Ok(context)
    }

    pub(crate) fn verdict(&self, rule: &RuleRow) -> Verdict {
        let Some(condition) = &rule.condition else {
            return Verdict::Matches;
        };
        let entity_ok = condition.legal_entity_ids.is_empty()
            || self
                .legal_entity_id
                .is_some_and(|entity| condition.legal_entity_ids.contains(&entity));
        let unit_ok = condition.org_unit_ids.is_empty()
            || self.subject.as_ref().is_some_and(|subject| {
                subject
                    .org_units
                    .iter()
                    .any(|unit| condition.org_unit_ids.contains(unit))
            });
        let type_ok = condition.request_type_codes.is_empty()
            || condition
                .request_type_codes
                .contains(&self.request_type_code);
        let amount_ok = condition
            .min_amount
            .is_none_or(|min| self.amount.is_some_and(|amount| amount > min.halalas()));
        if !type_ok {
            Verdict::OtherType
        } else if !entity_ok {
            Verdict::Not(TaskRuleMismatch::Entity)
        } else if !unit_ok {
            Verdict::Not(TaskRuleMismatch::OrgUnit)
        } else if !amount_ok {
            Verdict::Not(TaskRuleMismatch::Amount)
        } else {
            Verdict::Matches
        }
    }

    /// Whether the condition of `line` holds now (none = always).
    pub(crate) fn holds(&self, line: &TaskRuleLine, result: &Facts) -> bool {
        line.condition.as_ref().is_none_or(|condition| {
            Condition::parse_with_result(condition).is_ok_and(|condition| {
                condition.matches_with_result(&self.request_facts, &self.employee_facts, result)
            })
        })
    }

    /// The membership a spec names; `None` for a role and when there is no such person.
    pub(crate) fn person(&self, spec: &TaskAssigneeSpec) -> Option<Uuid> {
        match spec.kind {
            TaskAssigneeKind::Person => spec.membership_id,
            TaskAssigneeKind::Role => None,
            TaskAssigneeKind::SubjectManager => self
                .subject
                .as_ref()
                .and_then(|s| s.managers.first().copied()),
            TaskAssigneeKind::Subject => self.subject.as_ref().and_then(|s| s.membership_id),
            TaskAssigneeKind::LastApprover => self.last_approver,
            TaskAssigneeKind::Requester => self.requester,
        }
    }
}

/// The plan of `rule` for this event: its lines with their templates filled in, so a later edit of
/// the rule or of a template changes nothing that is running.
pub(crate) async fn plan_of(
    tx: &mut TenantTx,
    rule: &RuleRow,
    def: &EventDef,
    record: Option<TaskRecordLink>,
) -> Result<Plan, AppError> {
    let mut lines = Vec::with_capacity(rule.lines.len());
    for line in &rule.lines {
        let mut line = line.clone();
        if let Some(id) = line.template_id
            && let Some(template) = crate::templates::load(tx, id).await?
        {
            line.title = line.title.or(Some(template.title_pattern));
            line.details = line.details.or(template.details);
            line.priority = line.priority.or(Some(template.priority));
            if line.checklist.is_empty() {
                line.checklist = template.checklist;
            }
            if line.result_fields.is_empty() {
                line.result_fields = template.result_fields;
            }
        }
        line.title = line.title.or_else(|| Some(def.code.to_owned()));
        lines.push(line);
    }
    Ok(Plan {
        seeded: rule.seeded,
        record,
        reassign_allowed: rule.reassign_allowed,
        escalation_role_id: rule.escalation_role_id,
        escalation_days: rule.escalation_days,
        lines,
    })
}

/// Decides the lines of `run` that come after line `parent` (`None` = with the event), once each:
/// opens their tasks or notes why not. Returns the number of new tasks.
async fn open_lines(
    tx: &mut TenantTx,
    run: &Run,
    def: &EventDef,
    context: &Context,
    parent: Option<i32>,
    result: &Facts,
) -> Result<u32, AppError> {
    let mut created = 0;
    for (index, line) in run.plan.after(parent) {
        if runs::decided(tx, run.id, index).await? {
            continue;
        }
        let (outcome, note, task_id) = if context.holds(line, result) {
            open_line(tx, run, def, context, index, line).await?
        } else {
            (TaskRuleStepOutcome::ConditionFalse, None, None)
        };
        runs::step(tx, run.id, index, outcome, note, task_id).await?;
        if outcome == TaskRuleStepOutcome::Opened {
            created += 1;
        } else {
            tracing::info!(rule_id = %run.rule_id, line = index, outcome = outcome.db_value(), "task rule line skipped");
        }
    }
    Ok(created)
}

/// A plan line for some termination reasons or contract types needs facts of an exit that no event brings
/// yet (A3): it opens nothing.
pub(crate) fn needs_exit_facts(line: &TaskRuleLine) -> bool {
    !line.termination_reasons.is_empty() || !line.contract_types.is_empty()
}

/// What was decided for one line: the outcome, a note and the task.
type Decision = (TaskRuleStepOutcome, Option<TaskRuleStepNote>, Option<Uuid>);

async fn open_line(
    tx: &mut TenantTx,
    run: &Run,
    def: &EventDef,
    context: &Context,
    index: i32,
    line: &TaskRuleLine,
) -> Result<Decision, AppError> {
    if needs_exit_facts(line) {
        return Ok((TaskRuleStepOutcome::NotSupported, None, None));
    }
    let plan = &run.plan;
    let (proof_mode, proof_state) = match (def.proof_state, plan.record) {
        (Some(state), Some(_)) => (TaskProofMode::Record, Some(state.to_owned())),
        (Some(_), None) => return Ok((TaskRuleStepOutcome::NoRecord, None, None)),
        // The last tick cannot carry answers: such a task closes by hand, once every item is ticked.
        (None, _) if !line.checklist.is_empty() && line.result_fields.is_empty() => {
            (TaskProofMode::Checklist, None)
        }
        (None, _) => (TaskProofMode::OwnWord, None),
    };
    let Some(target) = resolve_assignee(tx, &line.assignee, context).await? else {
        return Ok((TaskRuleStepOutcome::NoAssignee, None, None));
    };
    let target = if def.code == TELL_EVENT {
        match teller(tx, context, target).await? {
            Some(target) => target,
            None if context.untold.is_some() => {
                return Ok((TaskRuleStepOutcome::SubjectNotTold, None, None));
            }
            None => return Ok((TaskRuleStepOutcome::NoAssignee, None, None)),
        }
    } else if tells_untold(tx, context, &target).await? {
        return Ok((TaskRuleStepOutcome::SubjectNotTold, None, None));
    } else {
        target
    };
    let pattern = line.title.as_deref().unwrap_or(def.code);
    // Days count from the day the line opens.
    let due = match line.due.kind {
        TaskDueKind::AfterEvent | TaskDueKind::EventDate => {
            add_days(context.today, i64::from(line.due.days))
        }
    };
    let task = NewTask {
        title: crate::templates::render(pattern, context.subject_name.as_deref(), None, None),
        title_key: if plan.seeded && line.template_id.is_none() {
            Some(def.title_key.to_owned())
        } else {
            None
        },
        details: line.details.clone(),
        source: Some(def.source),
        record: plan.record,
        source_ref: Some(run.source_ref),
        subject_employee_id: context.subject_employee_id,
        requester_membership_id: context.requester,
        rule_id: Some(run.rule_id),
        rule_line: Some(index),
        template_id: line.template_id,
        assignee_membership_id: target.person,
        pool_role_id: target.pool,
        priority: Some(line.priority.unwrap_or(TaskPriority::Normal)),
        due_on: Some(due.max(context.today)),
        proof_mode: Some(proof_mode),
        proof_state,
        reassign_allowed: Some(plan.reassign_allowed),
        escalation_role_id: plan.escalation_role_id,
        escalation_days: plan.escalation_days,
        checklist: line.checklist.clone(),
        result_fields: line.result_fields.clone(),
        ..NewTask::default()
    };
    let note = target
        .fallback
        .then_some(TaskRuleStepNote::AssigneeFallback);
    let Some(id) = store::insert(tx, &task, context.today.year()).await? else {
        // Made before runs existed, and the event came again: the task is there already.
        let id: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM tasks WHERE tenant_id = $1 AND rule_id = $2 AND source_ref = $3 AND rule_line = $4",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run.rule_id)
        .bind(run.source_ref)
        .bind(index)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find rule task"))?;
        let id = id.ok_or_else(AppError::internal)?;
        return Ok((TaskRuleStepOutcome::Opened, None, Some(id)));
    };
    let row = store::load(tx, id).await?.ok_or_else(AppError::internal)?;
    let doers = store::doers(tx, &row).await?;
    store::notify(
        tx,
        alerts::NotificationKind::TaskAssigned,
        &row,
        &doers,
        None,
        None,
    )
    .await?;
    tracing::info!(task_id = %id, rule_id = %run.rule_id, "automatic task created");
    Ok((TaskRuleStepOutcome::Opened, note, Some(id)))
}

/// Who gets the task of a line: a person or a role pool.
struct Target {
    person: Option<Uuid>,
    pool: Option<Uuid>,
    /// Nobody fitted the line, so the stand-in pool got it.
    fallback: bool,
}

/// The person or pool of a rule line; a person or role that is gone falls back to the stand-in pool
/// ([`crate::doers::stand_in`]); `None` when that is missing too (the line is skipped).
async fn resolve_assignee(
    tx: &mut TenantTx,
    spec: &TaskAssigneeSpec,
    context: &Context,
) -> Result<Option<Target>, AppError> {
    if spec.kind == TaskAssigneeKind::Role
        && let Some(role) = spec.role_id
        && !access::pools::names(tx, &[role]).await?.is_empty()
    {
        return Ok(Some(Target {
            person: None,
            pool: Some(role),
            fallback: false,
        }));
    }
    if let Some(person) = context.person(spec)
        && crate::doers::is_there(tx, spec.kind, person, context.today).await?
    {
        return Ok(Some(Target {
            person: Some(person),
            pool: None,
            fallback: false,
        }));
    }
    Ok(crate::doers::stand_in(tx).await?.map(|role| Target {
        person: None,
        pool: Some(role),
        fallback: true,
    }))
}

/// Who tells the employee of his violation: never himself. A role with somebody else in it keeps the task; else the owners of the
/// company get it. `None`: nobody but himself is there.
async fn teller(
    tx: &mut TenantTx,
    context: &Context,
    target: Target,
) -> Result<Option<Target>, AppError> {
    let somebody_else = |members: Vec<Uuid>| {
        members
            .into_iter()
            .any(|member| Some(member) != context.untold)
    };
    let fits = match (target.person, target.pool) {
        (Some(person), _) => Some(person) != context.untold,
        (None, Some(role)) => somebody_else(access::pools::members(tx, role).await?),
        (None, None) => false,
    };
    if fits {
        return Ok(Some(target));
    }
    let Some(owners) = access::roles::find_role(tx, "owner").await? else {
        return Ok(None);
    };
    Ok(
        somebody_else(access::pools::members(tx, owners.id).await?).then_some(Target {
            person: None,
            pool: Some(owners.id),
            fallback: true,
        }),
    )
}

/// Would `target` tell the person the request is about of it, who must not know? So does a pool he is in: its
/// members see the task and are told.
async fn tells_untold(
    tx: &mut TenantTx,
    context: &Context,
    target: &Target,
) -> Result<bool, AppError> {
    let Some(untold) = context.untold else {
        return Ok(false);
    };
    if target.person == Some(untold) {
        return Ok(true);
    }
    match target.pool {
        Some(role) => Ok(access::pools::members(tx, role).await?.contains(&untold)),
        None => Ok(false),
    }
}

/// Whether `line` will open nothing for that reason ([`crate::upcoming`]). Who approves last is not known before.
pub(crate) async fn kept_from_subject(
    tx: &mut TenantTx,
    context: &Context,
    line: &TaskRuleLine,
) -> Result<bool, AppError> {
    if context.untold.is_none() || line.assignee.kind == TaskAssigneeKind::LastApprover {
        return Ok(false);
    }
    match resolve_assignee(tx, &line.assignee, context).await? {
        Some(target) => tells_untold(tx, context, &target).await,
        None => Ok(false),
    }
}

/// A rule's task closed as done: tell the receivers of its result, then decide the lines after it.
/// Idempotent; a task reopened or cancelled in the meantime opens nothing.
async fn on_task_closed(
    tx: &mut TenantTx,
    task_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Applied, AppError> {
    let mut applied = Applied::default();
    let Some(row) = store::load(tx, task_id).await? else {
        return Ok(applied);
    };
    let (Some(rule_id), Some(source_ref), Some(index)) =
        (row.rule_id, row.source_ref, row.rule_line)
    else {
        return Ok(applied);
    };
    if row.state != TaskState::Done {
        return Ok(applied);
    }
    // Tasks made before runs existed have no plan: nothing comes after them.
    let Some(run) = runs::of(tx, rule_id, source_ref).await? else {
        return Ok(applied);
    };
    let Some(line) = usize::try_from(index)
        .ok()
        .and_then(|index| run.plan.lines.get(index))
    else {
        return Ok(applied);
    };
    let Some(def) = event_def(&run.event_code) else {
        return Ok(applied);
    };
    let Some(facts) = approvals::requests::follow_up_facts(tx, source_ref).await? else {
        return Ok(applied);
    };
    let context = Context::of(tx, &facts, now).await?;
    tell_receivers(tx, &row, &line.result_to, &context).await?;
    if matches!(
        approvals::requests::status_of(tx, source_ref).await?,
        Some(RequestStatus::Cancelled | RequestStatus::Rejected)
    ) {
        for (next, _) in run.plan.after(Some(index)) {
            runs::step(
                tx,
                run.id,
                next,
                TaskRuleStepOutcome::SourceCancelled,
                None,
                None,
            )
            .await?;
        }
        return Ok(applied);
    }
    let result = match &row.result_facts {
        Some(serde_json::Value::Object(facts)) => facts.clone(),
        _ => Facts::new(),
    };
    applied.created = open_lines(tx, &run, def, &context, Some(index), &result).await?;
    Ok(applied)
}

/// Gives the people of `specs` the right to read the result of `row` and tells them it is done. The
/// notice carries the task number only. Nobody fits → nobody is told (no fallback: an answer goes
/// only to whom HR chose).
async fn tell_receivers(
    tx: &mut TenantTx,
    row: &TaskRow,
    specs: &[TaskAssigneeSpec],
    context: &Context,
) -> Result<(), AppError> {
    let mut receivers: Vec<Uuid> = Vec::new();
    for spec in specs {
        if spec.kind == TaskAssigneeKind::Role {
            if let Some(role) = spec.role_id {
                receivers.extend(access::pools::members(tx, role).await?);
            }
        } else if let Some(person) = context.person(spec)
            && access::pools::is_active_member(tx, person).await?
        {
            receivers.push(person);
        }
    }
    receivers.retain(|member| Some(*member) != context.untold);
    receivers.sort_unstable();
    receivers.dedup();
    if receivers.len() > RECEIVERS_MAX {
        tracing::warn!(task_id = %row.id, "a task result has too many receivers; the rest is not told");
        receivers.truncate(RECEIVERS_MAX);
    }
    if receivers.is_empty() {
        return Ok(());
    }
    sqlx::query("UPDATE tasks SET result_receiver_ids = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(row.id)
        .bind(&receivers)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("store result receivers"))?;
    receivers.retain(|member| Some(*member) != row.closed_by_membership_id);
    // The number only: a receiver is not shown whom the task is about or when it was due.
    let mut notice = alerts::Notice::new(
        alerts::NotificationKind::TaskDone,
        alerts::EntityType::Task,
        row.id,
    )
    .with(alerts::NotificationParams {
        task_number: Some(row.number.clone()),
        ..alerts::NotificationParams::default()
    });
    // One notice per close, however often the event is delivered.
    if let Some(at) = row.closed_at {
        notice = notice.once_per(at.timestamp_micros().to_string());
    }
    alerts::notify(tx, &notice, &receivers).await?;
    Ok(())
}

/// Closes the open RECORD tasks of `link` waiting for `state` (PROVEN, «وصل الإثبات»).
pub(crate) async fn prove(
    tx: &mut TenantTx,
    link: TaskRecordLink,
    state: &str,
    now: DateTime<Utc>,
) -> Result<Applied, AppError> {
    let rows = open_tasks_of(tx, link, Some(state)).await?;
    let mut applied = Applied::default();
    for row in rows {
        if close(
            tx,
            row.id,
            TaskState::Done,
            TaskClosure::Proven,
            None,
            None,
            now,
        )
        .await?
        {
            applied.proven += 1;
            store::event(
                tx,
                row.id,
                TaskEventKind::ProofReceived,
                None,
                row.rule_id,
                None,
                Some(state.to_owned()),
                None,
            )
            .await?;
            if let Some(creator) = row.creator_membership_id {
                store::notify(
                    tx,
                    alerts::NotificationKind::TaskDone,
                    &row,
                    &[creator],
                    None,
                    None,
                )
                .await?;
            }
        }
    }
    Ok(applied)
}

/// The open RECORD tasks linked to `link` (waiting for `state` when given).
async fn open_tasks_of(
    tx: &mut TenantTx,
    link: TaskRecordLink,
    state: Option<&str>,
) -> Result<Vec<TaskRow>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        crate::store::task_columns!(),
        " FROM tasks t WHERE t.tenant_id = $1 AND t.record_type = $2 AND t.record_id = $3 \
           AND t.state = ANY($4) AND t.proof_mode = 'RECORD' AND ($5::text IS NULL OR t.proof_state = $5) \
         ORDER BY t.created_at FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(link.record_type.db_value())
    .bind(link.id)
    .bind(crate::model::OPEN_STATES.as_slice())
    .bind(state)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read tasks of record"))?;
    rows.iter()
        .map(store::to_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task"))
}

/// Cancels the open AUTOMATIC tasks made from `source_ref` or linked to `record` (SOURCE_CANCELLED,
/// «أُلغي المصدر»); the assignees are told.
async fn cancel_source(
    tx: &mut TenantTx,
    source_ref: Option<Uuid>,
    record: Option<TaskRecordLink>,
    now: DateTime<Utc>,
) -> Result<Applied, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        crate::store::task_columns!(),
        " FROM tasks t WHERE t.tenant_id = $1 AND t.rule_id IS NOT NULL AND t.state = ANY($2) \
           AND (($3::uuid IS NOT NULL AND t.source_ref = $3) \
                OR ($4::text IS NOT NULL AND t.record_type = $4 AND t.record_id = $5)) \
         ORDER BY t.created_at FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(crate::model::OPEN_STATES.as_slice())
    .bind(source_ref)
    .bind(record.map(|link| link.record_type.db_value()))
    .bind(record.map(|link| link.id))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read tasks of source"))?;
    let rows = rows
        .iter()
        .map(store::to_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task"))?;
    let mut applied = Applied::default();
    for row in rows {
        if close(
            tx,
            row.id,
            TaskState::Cancelled,
            TaskClosure::SourceCancelled,
            None,
            None,
            now,
        )
        .await?
        {
            applied.cancelled += 1;
            store::event(
                tx,
                row.id,
                TaskEventKind::Cancelled,
                None,
                row.rule_id,
                None,
                Some("SOURCE_CANCELLED".into()),
                None,
            )
            .await?;
            let doers = store::doers(tx, &row).await?;
            store::notify(
                tx,
                alerts::NotificationKind::TaskCancelled,
                &row,
                &doers,
                None,
                None,
            )
            .await?;
        }
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_map_to_catalog_events_and_records() {
        assert_eq!(request_events(None), vec!["REQUEST_APPROVED"]);
        assert_eq!(
            request_events(Some("loans")),
            vec!["REQUEST_APPROVED", "LOAN_APPROVED"]
        );
        assert_eq!(
            request_events(Some("letters")),
            vec!["REQUEST_APPROVED", "LETTER_APPROVED"]
        );
        let id = Uuid::now_v7();
        assert_eq!(
            module_record(Some("loans"), Some(id)),
            Some(TaskRecordLink {
                record_type: TaskRecordType::Loan,
                id
            })
        );
        assert_eq!(module_record(Some("time"), Some(id)), None);
        // Two kinds of payroll: only the run is a record of tasks.
        let of = |code| request_record(Some(code), Some("payroll"), Some(id));
        let run = of("payroll_run").unwrap();
        assert_eq!(run.record_type, TaskRecordType::PayrollRun);
        assert_eq!(of("business_trip"), None);
        assert_eq!(module_record(Some("loans"), None), None);
        assert!(jobs::is_valid_name(APPLY_JOB.as_str()));
        assert!(jobs::is_valid_name(RECORD_STATE_CHANGED.as_str()));
        for code in request_events(Some("leave")) {
            assert!(event_def(code).is_some_and(|def| def.available));
        }
    }

    /// T-0234: the hand lists before the descriptors give the same answers. Kept until the old lists
    /// are gone everywhere.
    #[test]
    fn the_descriptors_answer_as_the_old_lists() {
        const OLD_REQUEST_EVENTS: [(&str, Option<&str>); 4] = [
            ("REQUEST_APPROVED", None),
            ("LEAVE_APPROVED", Some("leave")),
            ("LOAN_APPROVED", Some("loans")),
            ("LETTER_APPROVED", Some("letters")),
        ];
        fn old_module_record(module: &str) -> Option<TaskRecordType> {
            Some(match module {
                "leave" => TaskRecordType::LeaveRequest,
                "loans" => TaskRecordType::Loan,
                "letters" => TaskRecordType::Letter,
                "discipline" => TaskRecordType::Violation,
                "payroll" => TaskRecordType::PayrollRun,
                "eos" => TaskRecordType::EosSettlement,
                _ => return None,
            })
        }
        let id = Uuid::now_v7();
        let modules = [
            "leave",
            "loans",
            "letters",
            "discipline",
            "payroll",
            "eos",
            "time",
            "custody",
            "other",
        ];
        for module in modules.iter().map(|module| Some(*module)).chain([None]) {
            let old: Vec<&str> = OLD_REQUEST_EVENTS
                .iter()
                .filter(|(_, owner)| owner.is_none() || *owner == module)
                .map(|(code, _)| *code)
                .collect();
            assert_eq!(request_events(module), old, "{module:?}");
            let old_link = module
                .and_then(old_module_record)
                .map(|record_type| TaskRecordLink { record_type, id });
            assert_eq!(module_record(module, Some(id)), old_link, "{module:?}");
        }
        for (code, owner) in OLD_REQUEST_EVENTS {
            assert_eq!(module_of_event(code), Some(owner), "{code}");
        }
        assert_eq!(module_of_event("PAYROLL_RUN_LOCKED"), None);
        assert_eq!(request_event_owners().count(), OLD_REQUEST_EVENTS.len());
    }
}
