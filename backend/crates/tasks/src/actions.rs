//! The actions on one task (spec 11 §3.2) and the bulk bar (§1). Every action locks the task row
//! first (`FOR UPDATE`), so two people acting at once are serialized: the second one sees the
//! first one's result and gets 409 STATE_CHANGED (a late take, a done after a cancel …). An
//! optional `version` refuses an action on a stale screen the same way.
//!
//! Rule P: `done` on a RECORD task is 409 NEEDS_PROOF; only the record's state (the engine) or the
//! audited override `close-unproven` closes it. No action here touches another module's record.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode};
use serde_json::json;
use uuid::Uuid;

use crate::model::{
    Task, TaskActionInput, TaskBulkAction, TaskBulkInput, TaskBulkItem, TaskBulkResult,
    TaskClosure, TaskDoneInput, TaskEventKind, TaskProofMode, TaskReassignInput, TaskState,
};
use crate::reach::{self, Relation};
use crate::store::{self, TaskRow};
use crate::tasks::{CompanyDay, company_day, reminder_allowed, reopenable};
use crate::{
    NEEDS_CHECKLIST, NEEDS_PROOF, TASK_CLOSE_UNPROVEN, Tasks, conflict, forbidden, invalid,
    optional_text, query_failed, reason_of, state_changed,
};

pub const TASK_CANCELLED: Action = Action::new("tasks.task.cancel");
pub const TASK_CLOSED_UNPROVEN: Action = Action::new("tasks.task.close_unproven");
pub const TASK_REASSIGNED: Action = Action::new("tasks.task.reassign");
pub const TASK_REOPENED: Action = Action::new("tasks.task.reopen");

const WAIT_REASON_MAX: usize = 300;
const REASON_MAX: usize = 300;
const UNPROVEN_REASON: (usize, usize) = (10, 500);
const BULK_MAX: usize = 100;

/// A locked task the caller may read.
struct Locked {
    tx: TenantTx,
    row: TaskRow,
    relation: Relation,
    day: CompanyDay,
}

async fn open(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    version: Option<i32>,
) -> Result<Locked, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let row = store::lock(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let (relation, _) = reach::readable(&mut tx, caller, &row).await?;
    if version.is_some_and(|version| version != row.version) {
        return Err(state_changed());
    }
    let day = company_day(&mut tx, module.clock.now()).await?;
    Ok(Locked {
        tx,
        row,
        relation,
        day,
    })
}

fn me(caller: &Caller<'_>) -> Option<Uuid> {
    Some(caller.principal.membership_id)
}

async fn audit_task(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    row: &TaskRow,
    after: serde_json::Value,
) -> Result<(), AppError> {
    // Codes and ids only: never the title, details or a reason.
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "task",
            entity_id: Some(row.id),
            before: Some(json!({
                "state": row.state.db_value(),
                "assignee_membership_id": row.assignee_membership_id,
                "pool_role_id": row.pool_role_id,
            })),
            after: Some(after),
        },
    )
    .await?;
    Ok(())
}

// --- take / start / wait / done -----------------------------------------------------------------

async fn do_take(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    input: &TaskActionInput,
) -> Result<(), AppError> {
    let Locked {
        mut tx,
        row,
        relation,
        ..
    } = open(module, caller, id, input.version).await?;
    if !relation.pool_member {
        return Err(forbidden());
    }
    if !row.state.is_open() || !row.in_pool() {
        return Err(state_changed());
    }
    sqlx::query(
        "UPDATE tasks SET assignee_membership_id = $3, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND assignee_membership_id IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("take task"))?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::Taken,
        me(caller),
        None,
        row.pool_role_id.map(|r| r.to_string()),
        Some(caller.principal.membership_id.to_string()),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A member of the pool role takes the task (409 STATE_CHANGED when someone took it first).
pub async fn take(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    input: &TaskActionInput,
) -> Result<Task, AppError> {
    do_take(module, caller, id, input).await?;
    crate::tasks::get(module, caller, id).await
}

/// The assignee starts (or resumes from WAITING) the task.
pub async fn start(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    input: &TaskActionInput,
) -> Result<Task, AppError> {
    let Locked {
        mut tx,
        row,
        relation,
        ..
    } = open(module, caller, id, input.version).await?;
    if !relation.assignee {
        return Err(forbidden());
    }
    if !matches!(row.state, TaskState::Open | TaskState::Waiting) {
        return Err(state_changed());
    }
    set_state(&mut tx, id, TaskState::InProgress, None).await?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::Started,
        me(caller),
        None,
        Some(row.state.db_value().to_owned()),
        Some(TaskState::InProgress.db_value().to_owned()),
        None,
    )
    .await?;
    tx.commit().await?;
    crate::tasks::get(module, caller, id).await
}

/// The assignee waits for someone else (reason 1–300, shown in the list).
pub async fn wait(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    input: &TaskActionInput,
) -> Result<Task, AppError> {
    let reason = reason_of(input.reason.as_deref(), 1, WAIT_REASON_MAX)?;
    let Locked {
        mut tx,
        row,
        relation,
        ..
    } = open(module, caller, id, input.version).await?;
    if !relation.assignee {
        return Err(forbidden());
    }
    if !matches!(row.state, TaskState::Open | TaskState::InProgress) {
        return Err(state_changed());
    }
    set_state(&mut tx, id, TaskState::Waiting, Some(&reason)).await?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::Waiting,
        me(caller),
        None,
        Some(row.state.db_value().to_owned()),
        Some(TaskState::Waiting.db_value().to_owned()),
        Some(&reason),
    )
    .await?;
    tx.commit().await?;
    crate::tasks::get(module, caller, id).await
}

async fn set_state(
    tx: &mut TenantTx,
    id: Uuid,
    state: TaskState,
    waiting: Option<&str>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE tasks SET state = $3, waiting_reason = $4, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(state.db_value())
    .bind(waiting)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("change task state"))?;
    Ok(())
}

/// Closes an open task (DONE or CANCELLED) with how it closed, who closed it, a reason and when
/// (the module's clock). `false` when it was no longer open. A rule's task that closes as DONE is
/// published in the same transaction, so what comes after it opens exactly when it closed (T-0199).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn close(
    tx: &mut TenantTx,
    id: Uuid,
    state: TaskState,
    closed_as: TaskClosure,
    by: Option<Uuid>,
    reason: Option<&str>,
    at: chrono::DateTime<chrono::Utc>,
) -> Result<bool, AppError> {
    let closed: Option<Option<Uuid>> = sqlx::query_scalar(
        "UPDATE tasks SET state = $3, closed_as = $4, closed_at = $8, closed_by_membership_id = $5, \
           close_reason = $6, waiting_reason = NULL, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND state = ANY($7) RETURNING rule_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(state.db_value())
    .bind(closed_as.db_value())
    .bind(by)
    .bind(reason)
    .bind(crate::model::OPEN_STATES.as_slice())
    .bind(at)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("close task"))?;
    if state == TaskState::Done && closed.flatten().is_some() {
        jobs::publish(
            tx,
            jobs::DomainEvent::new(crate::engine::TASK_CLOSED, json!({ "task_id": id })),
        )
        .await?;
    }
    Ok(closed.is_some())
}

/// The assignee marks a SELF task done (409 NEEDS_PROOF / NEEDS_CHECKLIST otherwise), with the result
/// the task asks for (422 `result.f1` …; T-0199). The creator of a manual task gets TASK_DONE.
pub async fn done(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    input: &TaskDoneInput,
) -> Result<Task, AppError> {
    let Locked {
        mut tx,
        row,
        relation,
        day,
    } = open(module, caller, id, input.version).await?;
    if !relation.assignee {
        return Err(forbidden());
    }
    if !row.state.is_open() {
        return Err(state_changed());
    }
    match row.proof_mode {
        TaskProofMode::Record => {
            return Err(conflict(
                "This task closes when the action is completed on its linked record.",
                "task",
                NEEDS_PROOF,
            ));
        }
        TaskProofMode::Checklist => {
            return Err(conflict(
                "This task closes when its checklist is complete.",
                "task",
                NEEDS_CHECKLIST,
            ));
        }
        TaskProofMode::OwnWord => {}
    }
    if let Some(answers) =
        crate::results::answers(&row.result_fields, input.result.as_ref(), day.today)?
    {
        let items = crate::tasks::checklist_items(&mut tx, id).await?;
        if items.iter().any(|(_, _, _, done_at, _)| done_at.is_none()) {
            return Err(conflict(
                "Tick every item of the checklist before closing this task.",
                "task",
                NEEDS_CHECKLIST,
            ));
        }
        sqlx::query(
            "UPDATE tasks SET result = $3, result_facts = $4 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(json!(answers.values))
        .bind(json!(answers.facts))
        .execute(&mut *tx)
        .await
        .map_err(query_failed("store task result"))?;
    }
    close(
        &mut tx,
        id,
        TaskState::Done,
        TaskClosure::OwnWord,
        me(caller),
        None,
        day.now,
    )
    .await?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::Done,
        me(caller),
        None,
        None,
        Some("SELF".into()),
        None,
    )
    .await?;
    if let Some(creator) = row.creator_membership_id {
        store::notify(
            &mut tx,
            alerts::NotificationKind::TaskDone,
            &row,
            &[creator],
            me(caller),
            None,
        )
        .await?;
    }
    tx.commit().await?;
    crate::tasks::get(module, caller, id).await
}

// --- reopen / cancel / close without proof ------------------------------------------------------

/// The creator or `tasks.task.manage` reopens a task closed by hand within 30 days (reason
/// required); a record-proven task, and a done task with a step after it, never reopens (409
/// NOT_REOPENABLE).
pub async fn reopen(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TaskActionInput,
) -> Result<Task, AppError> {
    let reason = reason_of(input.reason.as_deref(), 1, REASON_MAX)?;
    let Locked {
        mut tx,
        row,
        relation,
        day,
    } = open(module, caller, id, input.version).await?;
    if !(relation.creator || relation.manager) {
        return Err(forbidden());
    }
    if row.state.is_open() {
        return Err(state_changed());
    }
    if !reopenable(&row, day.now) || crate::runs::went_on(&mut tx, &row).await? {
        return Err(conflict(
            "This task cannot be reopened (closed by its record or its source, followed by a next step, or more than 30 days ago).",
            "task",
            "NOT_REOPENABLE",
        ));
    }
    sqlx::query(
        "UPDATE tasks SET state = 'OPEN', closed_as = NULL, closed_at = NULL, closed_by_membership_id = NULL, \
           close_reason = NULL, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("reopen task"))?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::Reopened,
        me(caller),
        None,
        row.closed_as.map(|c| c.db_value().to_owned()),
        Some(TaskState::Open.db_value().to_owned()),
        Some(&reason),
    )
    .await?;
    audit_task(
        &mut tx,
        caller,
        meta,
        TASK_REOPENED,
        &row,
        json!({ "state": "OPEN" }),
    )
    .await?;
    tx.commit().await?;
    crate::tasks::get(module, caller, id).await
}

async fn do_cancel(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    reason: Option<&str>,
    version: Option<i32>,
) -> Result<(), AppError> {
    let reason = reason_of(reason, 1, REASON_MAX)?;
    let Locked {
        mut tx,
        row,
        relation,
        day,
    } = open(module, caller, id, version).await?;
    if !((relation.creator && !row.automatic()) || relation.manager) {
        return Err(forbidden());
    }
    if !row.state.is_open() {
        return Err(state_changed());
    }
    close(
        &mut tx,
        id,
        TaskState::Cancelled,
        TaskClosure::Manual,
        me(caller),
        Some(&reason),
        day.now,
    )
    .await?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::Cancelled,
        me(caller),
        None,
        None,
        Some("MANUAL".into()),
        Some(&reason),
    )
    .await?;
    let doers = store::doers(&mut tx, &row).await?;
    store::notify(
        &mut tx,
        alerts::NotificationKind::TaskCancelled,
        &row,
        &doers,
        me(caller),
        None,
    )
    .await?;
    audit_task(
        &mut tx,
        caller,
        meta,
        TASK_CANCELLED,
        &row,
        json!({ "state": "CANCELLED", "closed_as": "MANUAL" }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The creator cancels his manual task, `tasks.task.manage` any task in reach (reason required);
/// the assignee is told (TASK_CANCELLED).
pub async fn cancel(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TaskActionInput,
) -> Result<Task, AppError> {
    do_cancel(
        module,
        caller,
        meta,
        id,
        input.reason.as_deref(),
        input.version,
    )
    .await?;
    crate::tasks::get(module, caller, id).await
}

/// Needs `tasks.task.close_unproven` covering the subject: closes a RECORD task without its proof
/// (reason 10–500). The UNPROVEN mark stays forever; audited (codes only, never the reason).
pub async fn close_unproven(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TaskActionInput,
) -> Result<Task, AppError> {
    let Locked {
        mut tx, row, day, ..
    } = open(module, caller, id, input.version).await?;
    let grants = reach::grants(&mut tx, caller, TASK_CLOSE_UNPROVEN).await?;
    if !reach::covers_subject(&mut tx, caller, &grants, row.subject_employee_id).await? {
        return Err(forbidden());
    }
    if row.proof_mode != TaskProofMode::Record {
        return Err(invalid("task", "NOT_RECORD_PROVEN"));
    }
    if !row.state.is_open() {
        return Err(state_changed());
    }
    let reason = reason_of(
        input.reason.as_deref(),
        UNPROVEN_REASON.0,
        UNPROVEN_REASON.1,
    )?;
    close(
        &mut tx,
        id,
        TaskState::Done,
        TaskClosure::Unproven,
        me(caller),
        Some(&reason),
        day.now,
    )
    .await?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::ClosedUnproven,
        me(caller),
        None,
        None,
        Some("UNPROVEN".into()),
        Some(&reason),
    )
    .await?;
    audit_task(
        &mut tx,
        caller,
        meta,
        TASK_CLOSED_UNPROVEN,
        &row,
        json!({ "state": "DONE", "closed_as": "UNPROVEN", "record_type": row.record.map(|r| r.record_type.db_value()),
                "record_id": row.record.map(|r| r.id) }),
    )
    .await?;
    tx.commit().await?;
    crate::tasks::get(module, caller, id).await
}

// --- remind / reassign / due --------------------------------------------------------------------

/// The creator or `tasks.task.manage` reminds the assignee (or the pool) now; once per 24 hours
/// (409 REMINDED_RECENTLY).
pub async fn remind(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    input: &TaskActionInput,
) -> Result<Task, AppError> {
    let Locked {
        mut tx,
        row,
        relation,
        day,
    } = open(module, caller, id, input.version).await?;
    if !(relation.creator || relation.manager) || relation.assignee {
        return Err(forbidden());
    }
    if !row.state.is_open() {
        return Err(state_changed());
    }
    if !reminder_allowed(&row, day.now) {
        return Err(conflict(
            "A reminder was sent less than 24 hours ago.",
            "task",
            "REMINDED_RECENTLY",
        ));
    }
    sqlx::query("UPDATE tasks SET last_reminded_at = $3, version = version + 1 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(day.now)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("mark task reminded"))?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::ReminderSent,
        me(caller),
        None,
        None,
        None,
        None,
    )
    .await?;
    let doers = store::doers(&mut tx, &row).await?;
    store::notify(
        &mut tx,
        alerts::NotificationKind::TaskReminder,
        &row,
        &doers,
        me(caller),
        Some(store::unique()),
    )
    .await?;
    tx.commit().await?;
    crate::tasks::get(module, caller, id).await
}

async fn do_reassign(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TaskReassignInput,
) -> Result<(), AppError> {
    let mut problems = Vec::new();
    crate::tasks::one_assignee(
        input.assignee_membership_id,
        input.pool_role_id,
        &mut problems,
    );
    let reason = optional_text(input.reason.as_deref(), "reason", REASON_MAX, &mut problems);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let Locked {
        mut tx,
        row,
        relation,
        ..
    } = open(module, caller, id, input.version).await?;
    if !row.state.is_open() {
        return Err(state_changed());
    }
    let privileged = relation.creator || relation.manager;
    if !privileged && !(relation.assignee && row.reassign_allowed) {
        return Err(forbidden());
    }
    let (person, pool) = match (input.assignee_membership_id, input.pool_role_id) {
        (Some(person), _) => {
            reach::check_assignee(&mut tx, caller, person, "assignee_membership_id").await?;
            // He would not find it, and nobody else would do it.
            if store::untold_subject(&mut tx, &row).await? == Some(person) {
                return Err(invalid("assignee_membership_id", "OUT_OF_REACH"));
            }
            (Some(person), row.pool_role_id)
        }
        (None, Some(role)) => {
            // The assignee may only hand the task back to its own pool (D5).
            if !privileged && row.pool_role_id != Some(role) {
                return Err(invalid("pool_role_id", "OUT_OF_REACH"));
            }
            if privileged {
                reach::check_pool(&mut tx, caller, role, "pool_role_id").await?;
            }
            // The same of a role that nobody else holds.
            if let Some(himself) = store::untold_subject(&mut tx, &row).await?
                && access::pools::members(&mut tx, role)
                    .await?
                    .iter()
                    .all(|member| *member == himself)
            {
                return Err(invalid("pool_role_id", "OUT_OF_REACH"));
            }
            (None, Some(role))
        }
        (None, None) => return Err(AppError::internal()),
    };
    if person == row.assignee_membership_id && pool == row.pool_role_id {
        return Err(invalid("assignee_membership_id", "UNCHANGED"));
    }
    sqlx::query(
        "UPDATE tasks SET assignee_membership_id = $3, pool_role_id = $4, \
           state = CASE WHEN state = 'WAITING' THEN 'OPEN' ELSE state END, \
           waiting_reason = NULL, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(person)
    .bind(pool)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("reassign task"))?;
    let kind = if person.is_none() {
        TaskEventKind::ReturnedToPool
    } else {
        TaskEventKind::Reassigned
    };
    store::event(
        &mut tx,
        id,
        kind,
        me(caller),
        None,
        row.assignee_membership_id
            .or(row.pool_role_id)
            .map(|v| v.to_string()),
        person.or(pool).map(|v| v.to_string()),
        reason.as_deref(),
    )
    .await?;
    let old = row.assignee_membership_id;
    let moved = store::load(&mut tx, id)
        .await?
        .ok_or_else(AppError::internal)?;
    let doers = store::doers(&mut tx, &moved).await?;
    store::notify(
        &mut tx,
        alerts::NotificationKind::TaskAssigned,
        &moved,
        &doers,
        me(caller),
        Some(store::unique()),
    )
    .await?;
    if let Some(old) = old.filter(|old| Some(*old) != person) {
        store::notify(
            &mut tx,
            alerts::NotificationKind::TaskReassigned,
            &moved,
            &[old],
            me(caller),
            Some(store::unique()),
        )
        .await?;
    }
    audit_task(
        &mut tx,
        caller,
        meta,
        TASK_REASSIGNED,
        &row,
        json!({ "assignee_membership_id": person, "pool_role_id": pool }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// To a person or into / back to a role pool (D5); the new and the old assignee are told.
pub async fn reassign(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TaskReassignInput,
) -> Result<Task, AppError> {
    do_reassign(module, caller, meta, id, input).await?;
    crate::tasks::get(module, caller, id).await
}

async fn do_change_due(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    due: NaiveDate,
) -> Result<(), AppError> {
    let Locked {
        mut tx,
        row,
        relation,
        day,
    } = open(module, caller, id, None).await?;
    if !((relation.creator && !row.automatic()) || relation.manager) {
        return Err(forbidden());
    }
    if !row.state.is_open() {
        return Err(state_changed());
    }
    if due < day.today {
        return Err(invalid("due_on", "IN_THE_PAST"));
    }
    sqlx::query(
        "UPDATE tasks SET due_on = $3, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(due)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("change task due date"))?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::DueChanged,
        me(caller),
        None,
        row.due_on.map(|d| d.to_string()),
        Some(due.to_string()),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// --- bulk ---------------------------------------------------------------------------------------

fn failure_code(error: &AppError) -> String {
    match error.code {
        ErrorCode::NotFound => "NOT_FOUND".to_owned(),
        ErrorCode::Forbidden => "FORBIDDEN".to_owned(),
        ErrorCode::Conflict => error
            .details
            .first()
            .map_or_else(|| "STATE_CHANGED".to_owned(), |detail| detail.code.clone()),
        ErrorCode::ValidationFailed => error
            .details
            .first()
            .filter(|detail| detail.code == "OUT_OF_REACH" || detail.code == "IN_THE_PAST")
            .map_or_else(|| "VALIDATION".to_owned(), |detail| detail.code.clone()),
        _ => "FAILED".to_owned(),
    }
}

/// One action on up to 100 tasks, each checked on its own (the single action's rules).
pub async fn bulk(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TaskBulkInput,
) -> Result<TaskBulkResult, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    tx.commit().await?;
    if input.ids.is_empty() {
        return Err(invalid("ids", "REQUIRED"));
    }
    if input.ids.len() > BULK_MAX {
        return Err(invalid("ids", "TOO_MANY"));
    }
    match input.action {
        TaskBulkAction::Reassign => {
            let mut problems = Vec::new();
            crate::tasks::one_assignee(
                input.assignee_membership_id,
                input.pool_role_id,
                &mut problems,
            );
            if !problems.is_empty() {
                return Err(AppError::validation(problems));
            }
        }
        TaskBulkAction::ChangeDue if input.due_on.is_none() => {
            return Err(invalid("due_on", "REQUIRED"));
        }
        TaskBulkAction::Cancel => {
            reason_of(input.reason.as_deref(), 1, REASON_MAX)?;
        }
        TaskBulkAction::ChangeDue => {}
    }
    let mut ids = input.ids.clone();
    ids.dedup();
    let mut items = Vec::with_capacity(ids.len());
    for id in ids {
        let outcome = match input.action {
            TaskBulkAction::Reassign => {
                let one = TaskReassignInput {
                    assignee_membership_id: input.assignee_membership_id,
                    pool_role_id: input.pool_role_id,
                    reason: input.reason.clone(),
                    version: None,
                };
                do_reassign(module, caller, meta, id, &one).await
            }
            TaskBulkAction::ChangeDue => {
                let due = input
                    .due_on
                    .map(|d: CivilDate| d.as_naive())
                    .ok_or_else(AppError::internal)?;
                do_change_due(module, caller, id, due).await
            }
            TaskBulkAction::Cancel => {
                do_cancel(module, caller, meta, id, input.reason.as_deref(), None).await
            }
        };
        items.push(match outcome {
            Ok(()) => TaskBulkItem {
                id,
                ok: true,
                code: None,
            },
            Err(error) if error.is_server_error() => return Err(error),
            Err(error) => TaskBulkItem {
                id,
                ok: false,
                code: Some(failure_code(&error)),
            },
        });
    }
    let ok_count = i32::try_from(items.iter().filter(|item| item.ok).count()).unwrap_or(i32::MAX);
    let failed_count = i32::try_from(items.len()).unwrap_or(i32::MAX) - ok_count;
    Ok(TaskBulkResult {
        items,
        ok_count,
        failed_count,
    })
}
