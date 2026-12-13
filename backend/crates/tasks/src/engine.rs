//! The rule engine and the proof matcher (spec 11 §11.3 engine (1)–(2)): the job [`APPLY_JOB`]
//! receives every subscribed outbox event and
//! - `request.approved` → the catalog events it is (REQUEST_APPROVED always; LEAVE / LOAN /
//!   LETTER_APPROVED by owning module) → every enabled matching rule creates its task lines
//!   **idempotently** (unique rule + source + line: a re-delivered event creates nothing); and it
//!   proves manual tasks linked to that request (REQUEST · APPROVED);
//! - `request.rejected` / `request.cancelled` → the open automatic tasks of that source are
//!   CANCELLED (SOURCE_CANCELLED) and their assignees told;
//! - [`RECORD_STATE_CHANGED`] `{record_type, record_id, state, cancelled}` (published by the owning
//!   modules, card part A3) → RECORD tasks of that record waiting for that state close as PROVEN;
//!   `cancelled: true` cancels the record's open automatic tasks.
//!
//! The engine only writes tasks; it never changes the record, a payroll run, a loan or an
//! end-of-service case. Payloads carry ids and codes only.

use chrono::{DateTime, Datelike, Utc};
use db::TenantTx;
use jobs::{BoxFuture, EventType, JobContext, JobFailure, JobHandler, JobKind};
use kernel::{AppError, Clock};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

use crate::actions::close;
use crate::model::{
    TaskAssigneeKind, TaskClosure, TaskDueKind, TaskEventKind, TaskPriority, TaskProofMode,
    TaskRecordLink, TaskRecordType, TaskState,
};
use crate::query_failed;
use crate::rules::{EventDef, RuleRow, event_def};
use crate::store::{self, NewTask, TaskRow};
use crate::tasks::company_day;
use crate::time::add_days;

/// The job every subscribed event is fanned out to.
pub const APPLY_JOB: JobKind = JobKind::from_static("tasks.rule.apply");
/// A record reached a state (published by the owning module in the same transaction; A3).
pub const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");

#[derive(Debug, Deserialize)]
struct Payload {
    event_type: String,
    event: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct RequestEvent {
    request_id: Uuid,
    module: Option<String>,
    entity_ref: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
struct StateEvent {
    record_type: String,
    record_id: Uuid,
    state: String,
    #[serde(default)]
    cancelled: bool,
}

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
            if let Some(link) = module_record(event.module.as_deref(), event.entity_ref) {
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
            let mut applied = prove(&mut tx, link, &event.state, now)
                .await
                .map_err(failed)?;
            if event.cancelled {
                applied.cancelled += cancel_source(&mut tx, None, Some(link), now)
                    .await
                    .map_err(failed)?
                    .cancelled;
            }
            applied
        }
        _ => Applied::default(),
    };
    tx.commit().await?;
    Ok(applied)
}

/// The record a module's request is about (leave request, loan, letter).
fn module_record(module: Option<&str>, entity: Option<Uuid>) -> Option<TaskRecordLink> {
    let record_type = match module? {
        "leave" => TaskRecordType::LeaveRequest,
        "loans" => TaskRecordType::Loan,
        "letters" => TaskRecordType::Letter,
        "discipline" => TaskRecordType::Violation,
        "payroll" => TaskRecordType::PayrollRun,
        "eos" => TaskRecordType::EosSettlement,
        _ => return None,
    };
    Some(TaskRecordLink {
        record_type,
        id: entity?,
    })
}

/// The catalog events of an approved request.
fn request_events(module: Option<&str>) -> Vec<&'static str> {
    let mut codes = vec!["REQUEST_APPROVED"];
    match module {
        Some("leave") => codes.push("LEAVE_APPROVED"),
        Some("loans") => codes.push("LOAN_APPROVED"),
        Some("letters") => codes.push("LETTER_APPROVED"),
        _ => {}
    }
    codes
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
    for code in request_events(event.module.as_deref()) {
        let Some(def) = event_def(code) else {
            continue;
        };
        for rule in crate::rules::enabled_rules(tx, code).await? {
            if !context.matches(&rule) {
                continue;
            }
            let record = match def.record_type {
                Some(TaskRecordType::Request) => Some(TaskRecordLink {
                    record_type: TaskRecordType::Request,
                    id: event.request_id,
                }),
                Some(record_type) => event
                    .entity_ref
                    .map(|id| TaskRecordLink { record_type, id }),
                None => None,
            };
            applied.created +=
                create_lines(tx, &rule, def, &context, record, event.request_id).await?;
        }
    }
    Ok(applied)
}

/// What the rule lines need to know about the event.
struct Context {
    subject_employee_id: Option<Uuid>,
    subject: Option<access::Subject>,
    subject_name: Option<String>,
    legal_entity_id: Option<Uuid>,
    requester: Option<Uuid>,
    last_approver: Option<Uuid>,
    request_type_code: String,
    amount: Option<i64>,
    today: chrono::NaiveDate,
}

impl Context {
    async fn of(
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
        Ok(Context {
            subject_employee_id: employee.as_ref().map(|e| e.id),
            legal_entity_id: employee.as_ref().map(|e| e.legal_entity_id),
            subject,
            subject_name,
            requester: Some(facts.requester_membership_id),
            last_approver: facts.last_approver_membership_id,
            request_type_code: facts.request_type_code.clone(),
            amount: facts.amount,
            today: day.today,
        })
    }

    fn matches(&self, rule: &RuleRow) -> bool {
        let Some(condition) = &rule.condition else {
            return true;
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
        entity_ok && unit_ok && type_ok && amount_ok
    }
}

/// Creates the lines of `rule` for one event (idempotent per rule + source + line). Returns the
/// number of new tasks.
async fn create_lines(
    tx: &mut TenantTx,
    rule: &RuleRow,
    def: &EventDef,
    context: &Context,
    record: Option<TaskRecordLink>,
    source_ref: Uuid,
) -> Result<u32, AppError> {
    let mut created = 0;
    for (index, line) in rule.lines.iter().enumerate() {
        // Plan-line conditions on termination reason / contract type need EOS facts (A3).
        if !line.termination_reasons.is_empty() || !line.contract_types.is_empty() {
            continue;
        }
        let template = match line.template_id {
            Some(id) => crate::templates::load(tx, id).await?,
            None => None,
        };
        let pattern = line
            .title
            .clone()
            .or_else(|| template.as_ref().map(|t| t.title_pattern.clone()))
            .unwrap_or_else(|| def.code.to_owned());
        let title = crate::templates::render(&pattern, context.subject_name.as_deref(), None, None);
        let (assignee, pool) = match resolve_assignee(
            tx,
            line.assignee.kind,
            &line.assignee,
            context,
        )
        .await?
        {
            Some(target) => target,
            None => {
                tracing::warn!(rule_id = %rule.id, line = index, "task rule line has no assignee; skipped");
                continue;
            }
        };
        let checklist = if line.checklist.is_empty() {
            template
                .as_ref()
                .map(|t| t.checklist.clone())
                .unwrap_or_default()
        } else {
            line.checklist.clone()
        };
        let (proof_mode, proof_state) = match (def.proof_state, record) {
            (Some(state), Some(_)) => (TaskProofMode::Record, Some(state.to_owned())),
            (Some(_), None) => {
                tracing::warn!(rule_id = %rule.id, "record-proven rule without a record; skipped");
                continue;
            }
            (None, _) if !checklist.is_empty() => (TaskProofMode::Checklist, None),
            (None, _) => (TaskProofMode::OwnWord, None),
        };
        let due = match line.due.kind {
            TaskDueKind::AfterEvent | TaskDueKind::EventDate => {
                add_days(context.today, i64::from(line.due.days))
            }
        };
        let task = NewTask {
            title,
            title_key: if rule.seeded && line.template_id.is_none() {
                Some(def.title_key.to_owned())
            } else {
                None
            },
            details: line
                .details
                .clone()
                .or_else(|| template.as_ref().and_then(|t| t.details.clone())),
            source: Some(def.source),
            record,
            source_ref: Some(source_ref),
            subject_employee_id: context.subject_employee_id,
            requester_membership_id: context.requester,
            rule_id: Some(rule.id),
            rule_line: i32::try_from(index).ok(),
            template_id: line.template_id,
            assignee_membership_id: assignee,
            pool_role_id: pool,
            priority: Some(
                line.priority
                    .or_else(|| template.as_ref().map(|t| t.priority))
                    .unwrap_or(TaskPriority::Normal),
            ),
            due_on: Some(due.max(context.today)),
            proof_mode: Some(proof_mode),
            proof_state,
            reassign_allowed: Some(rule.reassign_allowed),
            escalation_role_id: rule.escalation_role_id,
            escalation_days: rule.escalation_days,
            checklist,
            ..NewTask::default()
        };
        if let Some(id) = store::insert(tx, &task, context.today.year()).await? {
            created += 1;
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
            tracing::info!(task_id = %id, rule_id = %rule.id, "automatic task created");
        }
    }
    Ok(created)
}

/// (person, pool role) of a rule line; `None` when nobody fits (the line is skipped). A role that
/// is gone falls back to the HR admin pool.
async fn resolve_assignee(
    tx: &mut TenantTx,
    kind: TaskAssigneeKind,
    spec: &crate::model::TaskAssigneeSpec,
    context: &Context,
) -> Result<Option<(Option<Uuid>, Option<Uuid>)>, AppError> {
    let person = match kind {
        TaskAssigneeKind::Person => spec.membership_id,
        TaskAssigneeKind::Role => {
            if let Some(role) = spec.role_id
                && !access::pools::names(tx, &[role]).await?.is_empty()
            {
                return Ok(Some((None, Some(role))));
            }
            None
        }
        TaskAssigneeKind::SubjectManager => context
            .subject
            .as_ref()
            .and_then(|s| s.managers.first().copied()),
        TaskAssigneeKind::Subject => context.subject.as_ref().and_then(|s| s.membership_id),
        TaskAssigneeKind::LastApprover => context.last_approver,
    };
    if let Some(person) = person
        && access::pools::is_active_member(tx, person).await?
    {
        return Ok(Some((Some(person), None)));
    }
    Ok(access::roles::find_role(tx, "hr_admin")
        .await?
        .map(|role| (None, Some(role.id))))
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
        assert_eq!(module_record(Some("loans"), None), None);
        assert!(jobs::is_valid_name(APPLY_JOB.as_str()));
        assert!(jobs::is_valid_name(RECORD_STATE_CHANGED.as_str()));
        for code in request_events(Some("leave")) {
            assert!(event_def(code).is_some_and(|def| def.available));
        }
    }
}
