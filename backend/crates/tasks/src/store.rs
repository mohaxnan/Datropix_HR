//! Rows of migration 0035 and the pieces every service shares: load / insert a task, the task
//! number, the timeline, the display refs of the people and roles on a task, the notifications.
//! Everything runs in the caller's tenant transaction; no permission check here.

use std::collections::{BTreeSet, HashMap};

use approvals::form::FormField;
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Timestamp};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::model::{
    TaskClosure, TaskEventKind, TaskListItem, TaskMember, TaskPriority, TaskProofMode,
    TaskRecordLink, TaskRecordType, TaskRoleRef, TaskRuleRef, TaskSource, TaskState,
};
use crate::query_failed;

macro_rules! task_columns {
    () => {
        "t.id, t.number, t.title, t.title_key, t.details, t.source, t.record_type, t.record_id, t.source_ref, \
         t.subject_employee_id, t.requester_membership_id, t.creator_membership_id, t.rule_id, t.rule_line, \
         t.template_id, t.series_id, t.assignee_membership_id, t.pool_role_id, t.state, t.waiting_reason, \
         t.priority, t.due_on, t.due_at, t.proof_mode, t.proof_state, t.closed_as, t.closed_at, \
         t.closed_by_membership_id, t.close_reason, t.reassign_allowed, t.escalation_role_id, t.escalation_days, \
         t.last_reminded_at, t.version, t.created_at, t.updated_at, t.result_fields, t.result, t.result_facts, \
         t.result_receiver_ids"
    };
}
pub(crate) use task_columns;

/// One `tasks` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskRow {
    pub id: Uuid,
    pub number: String,
    pub title: String,
    pub title_key: Option<String>,
    pub details: Option<String>,
    pub source: TaskSource,
    pub record: Option<TaskRecordLink>,
    pub source_ref: Option<Uuid>,
    pub subject_employee_id: Option<Uuid>,
    pub requester_membership_id: Option<Uuid>,
    pub creator_membership_id: Option<Uuid>,
    pub rule_id: Option<Uuid>,
    pub rule_line: Option<i32>,
    pub template_id: Option<Uuid>,
    pub series_id: Option<Uuid>,
    pub assignee_membership_id: Option<Uuid>,
    pub pool_role_id: Option<Uuid>,
    pub state: TaskState,
    pub waiting_reason: Option<String>,
    pub priority: TaskPriority,
    pub due_on: Option<NaiveDate>,
    pub due_at: Option<DateTime<Utc>>,
    pub proof_mode: TaskProofMode,
    pub proof_state: Option<String>,
    pub closed_as: Option<TaskClosure>,
    pub closed_at: Option<DateTime<Utc>>,
    pub closed_by_membership_id: Option<Uuid>,
    pub close_reason: Option<String>,
    pub reassign_allowed: bool,
    pub escalation_role_id: Option<Uuid>,
    pub escalation_days: Option<i32>,
    pub last_reminded_at: Option<DateTime<Utc>>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// What closing the task asks for (T-0199; empty = nothing).
    pub result_fields: Vec<FormField>,
    pub result: Option<serde_json::Value>,
    /// The condition-usable part of `result`.
    pub result_facts: Option<serde_json::Value>,
    /// Who was told the result and may read it.
    pub result_receiver_ids: Vec<Uuid>,
}

impl TaskRow {
    /// What it was opened for: the record it links to and the source of its rule.
    pub fn records(&self) -> Vec<Uuid> {
        let record = self.record.as_ref().map(|record| record.id);
        record.into_iter().chain(self.source_ref).collect()
    }

    /// Waiting in the role pool (nobody took it).
    pub fn in_pool(&self) -> bool {
        self.assignee_membership_id.is_none()
    }

    /// Made by a rule (not a person).
    pub fn automatic(&self) -> bool {
        self.rule_id.is_some()
    }

    /// Calendar days past the due date (0 = due today) while open.
    pub fn overdue_days(&self, today: NaiveDate) -> Option<i32> {
        let due = self.due_on?;
        if !self.state.is_open() || due > today {
            return None;
        }
        i32::try_from((today - due).num_days()).ok()
    }

    /// Due within 2 days (not today, not past) while open.
    pub fn due_soon(&self, today: NaiveDate) -> bool {
        self.state.is_open()
            && self
                .due_on
                .is_some_and(|due| due > today && (due - today).num_days() <= 2)
    }

    /// The people and roles to show: (memberships + employees, roles).
    pub fn refs(&self) -> (Vec<Uuid>, Vec<Uuid>) {
        let people = [
            self.subject_employee_id,
            self.requester_membership_id,
            self.creator_membership_id,
            self.assignee_membership_id,
            self.closed_by_membership_id,
        ]
        .into_iter()
        .flatten()
        .collect();
        (people, self.pool_role_id.into_iter().collect())
    }
}

fn decode_err(_: &str) -> sqlx::Error {
    sqlx::Error::Decode("unknown code".into())
}

pub(crate) fn to_row(row: &PgRow) -> Result<TaskRow, sqlx::Error> {
    let code = |column: &str| -> Result<String, sqlx::Error> { row.try_get(column) };
    let record_type: Option<String> = row.try_get("record_type")?;
    let record_id: Option<Uuid> = row.try_get("record_id")?;
    let record = match (record_type, record_id) {
        (Some(kind), Some(id)) => Some(TaskRecordLink {
            record_type: TaskRecordType::from_db(&kind).ok_or_else(|| decode_err("record_type"))?,
            id,
        }),
        _ => None,
    };
    let closed_as: Option<String> = row.try_get("closed_as")?;
    let result_fields: serde_json::Value = row.try_get("result_fields")?;
    Ok(TaskRow {
        id: row.try_get("id")?,
        number: row.try_get("number")?,
        title: row.try_get("title")?,
        title_key: row.try_get("title_key")?,
        details: row.try_get("details")?,
        source: TaskSource::from_db(&code("source")?).ok_or_else(|| decode_err("source"))?,
        record,
        source_ref: row.try_get("source_ref")?,
        subject_employee_id: row.try_get("subject_employee_id")?,
        requester_membership_id: row.try_get("requester_membership_id")?,
        creator_membership_id: row.try_get("creator_membership_id")?,
        rule_id: row.try_get("rule_id")?,
        rule_line: row.try_get("rule_line")?,
        template_id: row.try_get("template_id")?,
        series_id: row.try_get("series_id")?,
        assignee_membership_id: row.try_get("assignee_membership_id")?,
        pool_role_id: row.try_get("pool_role_id")?,
        state: TaskState::from_db(&code("state")?).ok_or_else(|| decode_err("state"))?,
        waiting_reason: row.try_get("waiting_reason")?,
        priority: TaskPriority::from_db(&code("priority")?)
            .ok_or_else(|| decode_err("priority"))?,
        due_on: row.try_get("due_on")?,
        due_at: row.try_get("due_at")?,
        proof_mode: TaskProofMode::from_db(&code("proof_mode")?)
            .ok_or_else(|| decode_err("proof_mode"))?,
        proof_state: row.try_get("proof_state")?,
        closed_as: closed_as
            .map(|value| TaskClosure::from_db(&value).ok_or_else(|| decode_err("closed_as")))
            .transpose()?,
        closed_at: row.try_get("closed_at")?,
        closed_by_membership_id: row.try_get("closed_by_membership_id")?,
        close_reason: row.try_get("close_reason")?,
        reassign_allowed: row.try_get("reassign_allowed")?,
        escalation_role_id: row.try_get("escalation_role_id")?,
        escalation_days: row.try_get("escalation_days")?,
        last_reminded_at: row.try_get("last_reminded_at")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        result_fields: serde_json::from_value(result_fields)
            .map_err(|_| decode_err("result_fields"))?,
        result: row.try_get("result")?,
        result_facts: row.try_get("result_facts")?,
        result_receiver_ids: row.try_get("result_receiver_ids")?,
    })
}

/// The task `id` (no lock).
pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<TaskRow>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        task_columns!(),
        " FROM tasks t WHERE t.tenant_id = $1 AND t.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("load task"))?;
    row.as_ref()
        .map(to_row)
        .transpose()
        .map_err(query_failed("decode task"))
}

/// The task `id`, row-locked until the transaction ends (every action: concurrent takes / dones
/// queue here and the second one sees the first one's result).
pub(crate) async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<Option<TaskRow>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        task_columns!(),
        " FROM tasks t WHERE t.tenant_id = $1 AND t.id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock task"))?;
    row.as_ref()
        .map(to_row)
        .transpose()
        .map_err(query_failed("decode task"))
}

/// The next number `TSK-<year>-NNNNNN` of this company (one counter row per year, row-locked by the
/// upsert, so two creations never share a number).
pub(crate) async fn next_number(tx: &mut TenantTx, year: i32) -> Result<String, AppError> {
    let value: i64 = sqlx::query_scalar(
        "INSERT INTO task_counters (tenant_id, year, last_value) VALUES ($1, $2, 1) \
         ON CONFLICT (tenant_id, year) DO UPDATE SET last_value = task_counters.last_value + 1 \
         RETURNING last_value",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(year)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("next task number"))?;
    Ok(format!("TSK-{year:04}-{value:06}"))
}

/// A new task (the insert columns of migrations 0035 and 0045).
#[derive(Debug, Clone, Default)]
pub(crate) struct NewTask {
    pub title: String,
    pub title_key: Option<String>,
    pub details: Option<String>,
    pub source: Option<TaskSource>,
    pub record: Option<TaskRecordLink>,
    pub source_ref: Option<Uuid>,
    pub subject_employee_id: Option<Uuid>,
    pub requester_membership_id: Option<Uuid>,
    pub creator_membership_id: Option<Uuid>,
    pub rule_id: Option<Uuid>,
    pub rule_line: Option<i32>,
    pub template_id: Option<Uuid>,
    pub series_id: Option<Uuid>,
    pub assignee_membership_id: Option<Uuid>,
    pub pool_role_id: Option<Uuid>,
    pub priority: Option<TaskPriority>,
    pub due_on: Option<NaiveDate>,
    pub due_at: Option<DateTime<Utc>>,
    pub proof_mode: Option<TaskProofMode>,
    pub proof_state: Option<String>,
    pub reassign_allowed: Option<bool>,
    pub escalation_role_id: Option<Uuid>,
    pub escalation_days: Option<i32>,
    pub checklist: Vec<String>,
    pub result_fields: Vec<FormField>,
}

/// Inserts `task`, its checklist and the CREATED event. Rule tasks are idempotent: a second insert
/// with the same (rule, source, line) returns `None` and writes nothing.
pub(crate) async fn insert(
    tx: &mut TenantTx,
    task: &NewTask,
    year: i32,
) -> Result<Option<Uuid>, AppError> {
    let number = next_number(tx, year).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO tasks (tenant_id, number, title, title_key, details, source, record_type, record_id, source_ref, \
           subject_employee_id, requester_membership_id, creator_membership_id, rule_id, rule_line, template_id, \
           series_id, assignee_membership_id, pool_role_id, priority, due_on, due_at, proof_mode, proof_state, \
           reassign_allowed, escalation_role_id, escalation_days, result_fields) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, \
           $23, $24, $25, $26, $27) \
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&number)
    .bind(&task.title)
    .bind(&task.title_key)
    .bind(&task.details)
    .bind(task.source.unwrap_or(TaskSource::Manual).db_value())
    .bind(task.record.map(|link| link.record_type.db_value()))
    .bind(task.record.map(|link| link.id))
    .bind(task.source_ref)
    .bind(task.subject_employee_id)
    .bind(task.requester_membership_id)
    .bind(task.creator_membership_id)
    .bind(task.rule_id)
    .bind(task.rule_line)
    .bind(task.template_id)
    .bind(task.series_id)
    .bind(task.assignee_membership_id)
    .bind(task.pool_role_id)
    .bind(task.priority.unwrap_or(TaskPriority::Normal).db_value())
    .bind(task.due_on)
    .bind(task.due_at)
    .bind(task.proof_mode.unwrap_or(TaskProofMode::OwnWord).db_value())
    .bind(&task.proof_state)
    .bind(task.reassign_allowed.unwrap_or(true))
    .bind(task.escalation_role_id)
    .bind(task.escalation_days)
    .bind(serde_json::json!(task.result_fields))
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert task"))?;
    let Some(id) = id else {
        return Ok(None);
    };
    for (position, text) in task.checklist.iter().enumerate() {
        sqlx::query(
            "INSERT INTO task_checklist_items (tenant_id, task_id, position, text) VALUES ($1, $2, $3, $4)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(i32::try_from(position).unwrap_or(i32::MAX))
        .bind(text)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("insert checklist item"))?;
    }
    event(
        tx,
        id,
        TaskEventKind::Created,
        task.creator_membership_id,
        task.rule_id,
        None,
        None,
        None,
    )
    .await?;
    Ok(Some(id))
}

/// One timeline row. `from` / `to` hold codes, dates or ids only; `reason` is typed text.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn event(
    tx: &mut TenantTx,
    task_id: Uuid,
    kind: TaskEventKind,
    actor: Option<Uuid>,
    rule: Option<Uuid>,
    from: Option<String>,
    to: Option<String>,
    reason: Option<&str>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO task_events (tenant_id, task_id, kind, actor_membership_id, rule_id, from_value, to_value, reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(task_id)
    .bind(kind.db_value())
    .bind(actor)
    .bind(rule)
    .bind(from)
    .bind(to)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert task event"))?;
    Ok(())
}

/// The display names of the people and roles of some tasks.
#[derive(Debug, Default)]
pub(crate) struct Refs {
    people: HashMap<Uuid, EmployeeRef>,
    roles: HashMap<Uuid, access::pools::RoleName>,
    rules: HashMap<Uuid, TaskRuleRef>,
}

impl Refs {
    pub async fn load(
        tx: &mut TenantTx,
        people: &[Uuid],
        roles: &[Uuid],
        rules: &[Uuid],
    ) -> Result<Self, AppError> {
        let people: Vec<Uuid> = people
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let roles: Vec<Uuid> = roles
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let rules: Vec<Uuid> = rules
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let people = if people.is_empty() {
            HashMap::new()
        } else {
            people::insights::refs_by_employee_or_membership(tx, &people).await?
        };
        let roles = access::pools::names(tx, &roles).await?;
        let mut rule_refs = HashMap::new();
        if !rules.is_empty() {
            let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
                "SELECT id, name_ar, name_en FROM task_rules WHERE tenant_id = $1 AND id = ANY($2)",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(&rules)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read rule names"))?;
            for (id, name_ar, name_en) in rows {
                rule_refs.insert(
                    id,
                    TaskRuleRef {
                        id,
                        name_ar,
                        name_en,
                    },
                );
            }
        }
        Ok(Refs {
            people,
            roles,
            rules: rule_refs,
        })
    }

    pub fn member(&self, membership_id: Option<Uuid>) -> Option<TaskMember> {
        membership_id.map(|membership_id| TaskMember {
            membership_id,
            employee: self.people.get(&membership_id).cloned(),
        })
    }

    pub fn employee(&self, employee_id: Option<Uuid>) -> Option<EmployeeRef> {
        employee_id.and_then(|id| self.people.get(&id).cloned())
    }

    pub fn role(&self, role_id: Option<Uuid>) -> Option<TaskRoleRef> {
        role_id
            .and_then(|id| self.roles.get(&id))
            .map(|role| TaskRoleRef {
                id: role.id,
                code: role.code.clone(),
                name_ar: role.name_ar.clone(),
                name_en: role.name_en.clone(),
            })
    }

    pub fn rule(&self, rule_id: Option<Uuid>) -> Option<TaskRuleRef> {
        rule_id.and_then(|id| self.rules.get(&id).cloned())
    }
}

/// (total, done) checklist items per task.
pub(crate) async fn checklist_counts(
    tx: &mut TenantTx,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, (i32, i32)>, AppError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT task_id, count(*), count(done_at) FROM task_checklist_items \
         WHERE tenant_id = $1 AND task_id = ANY($2) GROUP BY task_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count checklist items"))?;
    Ok(rows
        .into_iter()
        .map(|(id, total, done)| {
            (
                id,
                (
                    i32::try_from(total).unwrap_or(i32::MAX),
                    i32::try_from(done).unwrap_or(i32::MAX),
                ),
            )
        })
        .collect())
}

/// The list row of `row`.
pub(crate) fn list_item(
    row: &TaskRow,
    refs: &Refs,
    counts: (i32, i32),
    today: NaiveDate,
) -> TaskListItem {
    TaskListItem {
        id: row.id,
        number: row.number.clone(),
        title: row.title.clone(),
        title_key: row.title_key.clone(),
        state: row.state,
        priority: row.priority,
        source: row.source,
        record: row.record,
        subject: refs.employee(row.subject_employee_id),
        assignee: refs.member(row.assignee_membership_id),
        pool_role: refs.role(row.pool_role_id),
        in_pool: row.in_pool(),
        due_on: row.due_on.map(CivilDate::from_naive),
        due_at: row.due_at.map(Timestamp::from_datetime),
        overdue_days: row.overdue_days(today),
        due_soon: row.due_soon(today),
        proof_mode: row.proof_mode,
        proof_state: row.proof_state.clone(),
        closed_as: row.closed_as,
        waiting_reason: row.waiting_reason.clone(),
        checklist_total: counts.0,
        checklist_done: counts.1,
        series_id: row.series_id,
        created_at: Timestamp::from_datetime(row.created_at),
        updated_at: Timestamp::from_datetime(row.updated_at),
        version: row.version,
        asks_result: !row.result_fields.is_empty(),
        result_only: false,
    }
}

// --- notifications ------------------------------------------------------------------------------

/// Who a task notification goes to: the assignee, or every member of the pool role.
pub(crate) async fn doers(tx: &mut TenantTx, row: &TaskRow) -> Result<Vec<Uuid>, AppError> {
    match (row.assignee_membership_id, row.pool_role_id) {
        (Some(assignee), _) => Ok(vec![assignee]),
        (None, Some(role)) => access::pools::members(tx, role).await,
        (None, None) => Ok(Vec::new()),
    }
}

/// The user of the person `row` is about, when he must not know of its record ([`crate::reach::kept_from`]).
pub(crate) async fn untold_subject(
    tx: &mut TenantTx,
    row: &TaskRow,
) -> Result<Option<Uuid>, AppError> {
    let records = row.records();
    let Some(employee) = row.subject_employee_id.filter(|_| !records.is_empty()) else {
        return Ok(None);
    };
    let Some(himself) = people::directory::memberships_of(tx, &[employee])
        .await?
        .remove(&employee)
    else {
        return Ok(None);
    };
    let directory = people::directory::PeopleDirectory;
    let kept = approvals::requests::untold_about(tx, &directory, himself).await?;
    Ok(kept
        .iter()
        .any(|id| records.contains(id))
        .then_some(himself))
}

/// Writes one TASK_* notification about `row` to `recipients` (never `except`, nor the person it is about when he must not know). Carries the task
/// number only: the title is read live by the UI, details and comments never travel.
pub(crate) async fn notify(
    tx: &mut TenantTx,
    kind: alerts::NotificationKind,
    row: &TaskRow,
    recipients: &[Uuid],
    except: Option<Uuid>,
    discriminator: Option<String>,
) -> Result<u64, AppError> {
    let mut recipients: Vec<Uuid> = recipients
        .iter()
        .copied()
        .filter(|member| Some(*member) != except)
        .collect();
    if let Some(himself) = untold_subject(tx, row).await? {
        recipients.retain(|member| *member != himself);
    }
    if recipients.is_empty() {
        return Ok(0);
    }
    let mut notice = alerts::Notice::new(kind, alerts::EntityType::Task, row.id)
        .about(row.subject_employee_id)
        .with(alerts::NotificationParams {
            task_number: Some(row.number.clone()),
            due_date: row.due_on.map(CivilDate::from_naive),
            ..alerts::NotificationParams::default()
        });
    if let Some(discriminator) = discriminator {
        notice = notice.once_per(discriminator);
    }
    alerts::notify(tx, &notice, &recipients).await
}

/// A discriminator that makes every call its own notification (reassign, remind, mention …).
pub(crate) fn unique() -> String {
    Uuid::now_v7().simple().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(state: TaskState, due: Option<NaiveDate>) -> TaskRow {
        TaskRow {
            id: Uuid::nil(),
            number: "TSK-2026-000001".into(),
            title: "x".into(),
            title_key: None,
            details: None,
            source: TaskSource::Manual,
            record: None,
            source_ref: None,
            subject_employee_id: None,
            requester_membership_id: None,
            creator_membership_id: None,
            rule_id: None,
            rule_line: None,
            template_id: None,
            series_id: None,
            assignee_membership_id: None,
            pool_role_id: None,
            state,
            waiting_reason: None,
            priority: TaskPriority::Normal,
            due_on: due,
            due_at: None,
            proof_mode: TaskProofMode::OwnWord,
            proof_state: None,
            closed_as: None,
            closed_at: None,
            closed_by_membership_id: None,
            close_reason: None,
            reassign_allowed: true,
            escalation_role_id: None,
            escalation_days: None,
            last_reminded_at: None,
            version: 1,
            created_at: DateTime::<Utc>::MIN_UTC,
            updated_at: DateTime::<Utc>::MIN_UTC,
            result_fields: Vec::new(),
            result: None,
            result_facts: None,
            result_receiver_ids: Vec::new(),
        }
    }

    #[test]
    fn overdue_and_due_soon_count_calendar_days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let yesterday = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let in_two = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        assert_eq!(
            row(TaskState::Open, Some(yesterday)).overdue_days(today),
            Some(1)
        );
        assert_eq!(
            row(TaskState::Open, Some(today)).overdue_days(today),
            Some(0)
        );
        assert_eq!(row(TaskState::Open, Some(in_two)).overdue_days(today), None);
        assert_eq!(
            row(TaskState::Done, Some(yesterday)).overdue_days(today),
            None
        );
        assert!(row(TaskState::Waiting, Some(in_two)).due_soon(today));
        assert!(!row(TaskState::Open, Some(today)).due_soon(today));
        assert!(!row(TaskState::Open, None).due_soon(today));
        assert!(row(TaskState::Open, None).in_pool());
    }
}
