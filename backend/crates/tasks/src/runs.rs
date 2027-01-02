//! The runs of the automatic rules (card T-0199, migration 0045): for every rule and event one row
//! that says whether the rule matched and keeps the plan as it was that day, and one row per decided
//! line. Both tables are insert-only. The engine writes them and opens later lines from the run's
//! own plan; `tasks.rule.manage` reads them as the log «what did the rule do, and why».

use std::collections::HashMap;

use access::Caller;
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, PageInfo, PageRequest, TenantContext, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::model::{
    TaskProgress, TaskRecordLink, TaskRuleLine, TaskRuleMismatch, TaskRuleRef, TaskRuleRun,
    TaskRuleRunOutcome, TaskRuleRunPage, TaskRuleStep, TaskRuleStepNote, TaskRuleStepOutcome,
    TaskState,
};
use crate::store::TaskRow;
use crate::tasks::decode_cursor;
use crate::{RULE_MANAGE, Tasks, query_failed};

/// A matched rule as it was at its event, templates filled into the lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Plan {
    /// A seeded rule: its tasks carry the translated title key of the event.
    pub seeded: bool,
    /// The record the event was about.
    pub record: Option<TaskRecordLink>,
    pub reassign_allowed: bool,
    pub escalation_role_id: Option<Uuid>,
    pub escalation_days: Option<i32>,
    pub lines: Vec<TaskRuleLine>,
}

impl Plan {
    /// The lines that open after line `parent` closes (`None` = with the event), with their index.
    pub fn after(&self, parent: Option<i32>) -> impl Iterator<Item = (i32, &TaskRuleLine)> {
        self.lines
            .iter()
            .enumerate()
            .filter(move |(_, line)| line.after.map(|after| after.line) == parent)
            .filter_map(|(index, line)| i32::try_from(index).ok().map(|index| (index, line)))
    }

    /// The lines that led to `line`, the first one first. Ends for any stored plan: every step goes
    /// to a lower index.
    fn before(&self, line: i32) -> Vec<i32> {
        let mut path = Vec::new();
        let mut current = line;
        while let Some(parent) = usize::try_from(current)
            .ok()
            .and_then(|index| self.lines.get(index))
            .and_then(|line| line.after)
            .map(|after| after.line)
            .filter(|parent| *parent < current)
        {
            path.push(parent);
            current = parent;
        }
        path.reverse();
        path
    }
}

/// A matched run.
#[derive(Debug, Clone)]
pub(crate) struct Run {
    pub id: Uuid,
    pub rule_id: Uuid,
    pub event_code: String,
    pub source_ref: Uuid,
    pub plan: Plan,
}

/// Starts the run of `rule_id` for this event; `None` when the event was already handled.
pub(crate) async fn start(
    tx: &mut TenantTx,
    rule_id: Uuid,
    event_code: &str,
    source_ref: Uuid,
    plan: Plan,
) -> Result<Option<Run>, AppError> {
    let id = insert(
        tx,
        rule_id,
        event_code,
        source_ref,
        TaskRuleRunOutcome::Matched,
        None,
        Some(&plan),
    )
    .await?;
    Ok(id.map(|id| Run {
        id,
        rule_id,
        event_code: event_code.to_owned(),
        source_ref,
        plan,
    }))
}

/// Notes that the rule did not match this event, and which part did not.
pub(crate) async fn not_matched(
    tx: &mut TenantTx,
    rule_id: Uuid,
    event_code: &str,
    source_ref: Uuid,
    mismatch: TaskRuleMismatch,
) -> Result<(), AppError> {
    insert(
        tx,
        rule_id,
        event_code,
        source_ref,
        TaskRuleRunOutcome::NotMatched,
        Some(mismatch),
        None,
    )
    .await
    .map(|_| ())
}

async fn insert(
    tx: &mut TenantTx,
    rule_id: Uuid,
    event_code: &str,
    source_ref: Uuid,
    outcome: TaskRuleRunOutcome,
    mismatch: Option<TaskRuleMismatch>,
    plan: Option<&Plan>,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, mismatch, plan) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (tenant_id, rule_id, source_ref) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(rule_id)
    .bind(event_code)
    .bind(source_ref)
    .bind(outcome.db_value())
    .bind(mismatch.map(TaskRuleMismatch::db_value))
    .bind(plan.map(|plan| json!(plan)))
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert task rule run"))
}

fn plan_of(value: serde_json::Value) -> Result<Plan, AppError> {
    serde_json::from_value(value).map_err(|_| {
        tracing::error!("a stored task rule plan does not decode");
        AppError::internal()
    })
}

/// The matched run that made the tasks of (`rule_id`, `source_ref`); `None` for tasks made before
/// runs existed.
pub(crate) async fn of(
    tx: &mut TenantTx,
    rule_id: Uuid,
    source_ref: Uuid,
) -> Result<Option<Run>, AppError> {
    let row: Option<(Uuid, String, serde_json::Value)> = sqlx::query_as(
        "SELECT id, event_code, plan FROM task_rule_runs \
         WHERE tenant_id = $1 AND rule_id = $2 AND source_ref = $3 AND plan IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(rule_id)
    .bind(source_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read task rule run"))?;
    row.map(|(id, event_code, plan)| {
        Ok(Run {
            id,
            rule_id,
            event_code,
            source_ref,
            plan: plan_of(plan)?,
        })
    })
    .transpose()
}

/// Whether line `line` of the run was already decided.
pub(crate) async fn decided(tx: &mut TenantTx, run_id: Uuid, line: i32) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM task_rule_steps WHERE tenant_id = $1 AND run_id = $2 AND line = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(line)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read task rule step"))
}

/// Writes what was decided for one line (once per run and line).
pub(crate) async fn step(
    tx: &mut TenantTx,
    run_id: Uuid,
    line: i32,
    outcome: TaskRuleStepOutcome,
    note: Option<TaskRuleStepNote>,
    task_id: Option<Uuid>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO task_rule_steps (tenant_id, run_id, line, outcome, note, task_id) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (tenant_id, run_id, line) DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(line)
    .bind(outcome.db_value())
    .bind(note.map(TaskRuleStepNote::db_value))
    .bind(task_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert task rule step"))?;
    Ok(())
}

/// The run of a task and the line of the task in it.
async fn run_of_task(tx: &mut TenantTx, row: &TaskRow) -> Result<Option<(Run, i32)>, AppError> {
    let (Some(rule_id), Some(source_ref), Some(line)) =
        (row.rule_id, row.source_ref, row.rule_line)
    else {
        return Ok(None);
    };
    Ok(of(tx, rule_id, source_ref).await?.map(|run| (run, line)))
}

/// A done task with a step after it does not reopen (card D3): that step was decided on its answer.
pub(crate) async fn went_on(tx: &mut TenantTx, row: &TaskRow) -> Result<bool, AppError> {
    if row.state != TaskState::Done {
        return Ok(false);
    }
    Ok(run_of_task(tx, row)
        .await?
        .is_some_and(|(run, line)| run.plan.after(Some(line)).next().is_some()))
}

/// The tasks of the steps that led to `row`, the first one first, when they gave a result.
pub(crate) async fn previous(tx: &mut TenantTx, row: &TaskRow) -> Result<Vec<TaskRow>, AppError> {
    let Some((run, line)) = run_of_task(tx, row).await? else {
        return Ok(Vec::new());
    };
    let path = run.plan.before(line);
    if path.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(concat!(
        "SELECT ",
        crate::store::task_columns!(),
        " FROM tasks t WHERE t.tenant_id = $1 AND t.rule_id = $2 AND t.source_ref = $3 AND t.rule_line = ANY($4) \
           AND t.state = 'DONE' AND t.result IS NOT NULL ORDER BY t.rule_line"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.rule_id)
    .bind(run.source_ref)
    .bind(&path)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read earlier results"))?;
    rows.iter()
        .map(crate::store::to_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task"))
}

// --- the log --------------------------------------------------------------------------------------

/// The filter of the log.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunFilter {
    pub rule_id: Option<Uuid>,
    /// The request the event was about.
    pub source_ref: Option<Uuid>,
}

/// (outcome, note, task id, task number, task state, at) of a decided line.
type StepRow = (
    String,
    Option<String>,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    DateTime<Utc>,
);

/// What the rules did and why, newest first (`tasks.rule.manage`, scope ALL). Codes, ids and task
/// numbers only: the answers are read on the tasks, with the rights of a task. A request about the reader
/// himself that he must not know of is left out (T-0299).
pub async fn list(
    module: &Tasks,
    caller: &Caller<'_>,
    filter: RunFilter,
    page: &PageRequest,
) -> Result<TaskRuleRunPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let (after_at, after_id) = after.unzip();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let me = caller.principal.membership_id;
    let mut refs = vec![me];
    refs.extend(people::directory::employee_of_membership(&mut tx, me).await?);
    let untold = approvals::requests::untold_about(&mut tx, &refs).await?;
    type RunRow = (
        Uuid,
        Uuid,
        String,
        String,
        String,
        Uuid,
        String,
        Option<String>,
        Option<serde_json::Value>,
        DateTime<Utc>,
    );
    let mut rows: Vec<RunRow> = sqlx::query_as(
        "SELECT r.id, r.rule_id, k.name_ar, k.name_en, r.event_code, r.source_ref, r.outcome, r.mismatch, r.plan, \
                r.created_at \
         FROM task_rule_runs r JOIN task_rules k ON k.tenant_id = r.tenant_id AND k.id = r.rule_id \
         WHERE r.tenant_id = $1 AND ($2::uuid IS NULL OR r.rule_id = $2) AND ($3::uuid IS NULL OR r.source_ref = $3) \
           AND ($4::timestamptz IS NULL OR (r.created_at, r.id) < ($4, $5)) \
           AND r.source_ref <> ALL($7) \
         ORDER BY r.created_at DESC, r.id DESC LIMIT $6",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.rule_id)
    .bind(filter.source_ref)
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .bind(&untold)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list task rule runs"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next = rows
        .last()
        .filter(|_| more)
        .map(|row| format!("{}_{}", row.9.timestamp_micros(), row.0.simple()));
    let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    let mut steps = decided_steps(&mut tx, &ids).await?;
    tx.commit().await?;
    let mut items = Vec::with_capacity(rows.len());
    for (id, rule_id, name_ar, name_en, event_code, source_ref, outcome, mismatch, plan, at) in rows
    {
        let plan = plan.map(plan_of).transpose()?;
        items.push(TaskRuleRun {
            id,
            rule: TaskRuleRef {
                id: rule_id,
                name_ar,
                name_en,
            },
            event_code,
            source_ref,
            outcome: TaskRuleRunOutcome::from_db(&outcome).ok_or_else(AppError::internal)?,
            mismatch: mismatch.as_deref().and_then(TaskRuleMismatch::from_db),
            steps: plan.map_or_else(Vec::new, |plan| {
                steps_of(&plan, |line| steps.remove(&(id, line)))
            }),
            created_at: Timestamp::from_datetime(at),
        });
    }
    let page = match next {
        Some(cursor) => PageInfo::more(cursor).map_err(|_| AppError::internal())?,
        None => PageInfo::last(),
    };
    Ok(TaskRuleRunPage { items, page })
}

/// What was decided for the lines of `runs`, by run and line.
async fn decided_steps(
    tx: &mut TenantTx,
    runs: &[Uuid],
) -> Result<HashMap<(Uuid, i32), StepRow>, AppError> {
    type Decided = (
        Uuid,
        i32,
        String,
        Option<String>,
        Option<Uuid>,
        Option<String>,
        Option<String>,
        DateTime<Utc>,
    );
    let decided: Vec<Decided> = sqlx::query_as(
        "SELECT s.run_id, s.line, s.outcome, s.note, s.task_id, t.number, t.state, s.at \
         FROM task_rule_steps s LEFT JOIN tasks t ON t.tenant_id = s.tenant_id AND t.id = s.task_id \
         WHERE s.tenant_id = $1 AND s.run_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list task rule steps"))?;
    Ok(decided
        .into_iter()
        .map(|(run, line, outcome, note, task, number, state, at)| {
            ((run, line), (outcome, note, task, number, state, at))
        })
        .collect())
}

/// How far the plans are that ran for each of `sources` (the exit cases of a list): every task of the plan, those that open later
/// included, without the cancelled ones and the lines that open none. A source without tasks is not in the answer. Numbers only and no
/// permission check: for a reader who may open the source itself.
pub async fn progress_of_sources(
    module: &Tasks,
    tenant: &TenantContext,
    sources: &[Uuid],
) -> Result<HashMap<Uuid, TaskProgress>, AppError> {
    if sources.is_empty() {
        return Ok(HashMap::new());
    }
    let mut tx = module.database.begin_tenant(tenant).await?;
    let runs: Vec<(Uuid, Uuid, serde_json::Value)> = sqlx::query_as(
        "SELECT id, source_ref, plan FROM task_rule_runs \
         WHERE tenant_id = $1 AND source_ref = ANY($2) AND plan IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sources)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the runs of sources"))?;
    let ids: Vec<Uuid> = runs.iter().map(|run| run.0).collect();
    let mut steps = decided_steps(&mut tx, &ids).await?;
    tx.commit().await?;
    let mut found: HashMap<Uuid, TaskProgress> = HashMap::new();
    for (id, source, plan) in runs {
        let (done, total) = counted(&steps_of(&plan_of(plan)?, |line| steps.remove(&(id, line))));
        if total > 0 {
            let of = found
                .entry(source)
                .or_insert(TaskProgress { done: 0, total: 0 });
            of.done += done;
            of.total += total;
        }
    }
    Ok(found)
}

/// Done tasks, and all that opened or may still open.
fn counted(steps: &[TaskRuleStep]) -> (i64, i64) {
    let (mut done, mut total) = (0, 0);
    for step in steps {
        let counts = match step.outcome {
            TaskRuleStepOutcome::Opened => step.task_state != Some(TaskState::Cancelled),
            other => other == TaskRuleStepOutcome::Waiting,
        };
        total += i64::from(counts);
        done += i64::from(step.task_state == Some(TaskState::Done));
    }
    (done, total)
}

/// «2 of 3 done» of the tasks the rules opened for a request (card D8): for its requester, for who
/// took part in deciding it, and for `tasks.rule.manage`. Anyone else gets 403, whether or not the
/// request exists. No title, person or answer. Counted as in the log: every opened step.
pub async fn progress(
    module: &Tasks,
    caller: &Caller<'_>,
    request_id: Uuid,
) -> Result<TaskProgress, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let party =
        approvals::requests::is_party(&mut tx, request_id, caller.principal.membership_id).await?;
    if party != Some(true) {
        caller.require(&mut tx, RULE_MANAGE).await?;
    }
    if party.is_none() {
        return Err(AppError::not_found());
    }
    let (done, total): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE t.state = 'DONE'), count(*) \
         FROM task_rule_runs r \
         JOIN task_rule_steps s ON s.tenant_id = r.tenant_id AND s.run_id = r.id AND s.outcome = 'OPENED' \
         JOIN tasks t ON t.tenant_id = s.tenant_id AND t.id = s.task_id \
         WHERE r.tenant_id = $1 AND r.source_ref = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count request tasks"))?;
    tx.commit().await?;
    Ok(TaskProgress { done, total })
}

/// Every line of the plan with what was decided; an undecided line waits while the task before it
/// may still close as done.
fn steps_of(plan: &Plan, mut decided: impl FnMut(i32) -> Option<StepRow>) -> Vec<TaskRuleStep> {
    let mut steps: Vec<TaskRuleStep> = Vec::with_capacity(plan.lines.len());
    for (index, line) in plan.lines.iter().enumerate() {
        let number = i32::try_from(index).unwrap_or(i32::MAX);
        let after_line = line.after.map(|after| after.line);
        let mut step = TaskRuleStep {
            line: number,
            after_line,
            title: line.title.clone().unwrap_or_default(),
            condition: line.condition.clone(),
            outcome: TaskRuleStepOutcome::NotReached,
            note: None,
            task_id: None,
            task_number: None,
            task_state: None,
            at: None,
        };
        match decided(number) {
            Some((outcome, note, task_id, task_number, task_state, at)) => {
                step.outcome = TaskRuleStepOutcome::from_db(&outcome)
                    .unwrap_or(TaskRuleStepOutcome::NotSupported);
                step.note = note.as_deref().and_then(TaskRuleStepNote::from_db);
                step.task_id = task_id;
                step.task_number = task_number;
                step.task_state = task_state.as_deref().and_then(TaskState::from_db);
                step.at = Some(Timestamp::from_datetime(at));
            }
            None => {
                let parent = after_line
                    .and_then(|line| usize::try_from(line).ok())
                    .and_then(|line| steps.get(line));
                if parent.is_some_and(|parent| match parent.outcome {
                    TaskRuleStepOutcome::Opened => parent.task_state != Some(TaskState::Cancelled),
                    other => other == TaskRuleStepOutcome::Waiting,
                }) {
                    step.outcome = TaskRuleStepOutcome::Waiting;
                }
            }
        }
        steps.push(step);
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines 1 and 2 come after 0, line 3 after 1.
    fn plan() -> Plan {
        let line = |after: Option<i32>| {
            json!({"title": "x", "assignee": {"kind": "SUBJECT"}, "due": {"kind": "AFTER_EVENT", "days": 1},
                   "after": after.map(|line| json!({"line": line}))})
        };
        serde_json::from_value(json!({
            "seeded": false, "record": null, "reassign_allowed": true, "escalation_role_id": null,
            "escalation_days": null, "lines": [line(None), line(Some(0)), line(Some(0)), line(Some(1))],
        }))
        .unwrap()
    }

    #[test]
    fn lines_open_after_their_parent_and_know_their_path() {
        let plan = plan();
        let after = |parent| plan.after(parent).map(|(line, _)| line).collect::<Vec<_>>();
        assert_eq!(after(None), vec![0]);
        assert_eq!(after(Some(0)), vec![1, 2]);
        assert_eq!(after(Some(3)), Vec::<i32>::new());
        assert_eq!(plan.before(3), vec![0, 1]);
        assert_eq!(plan.before(0), Vec::<i32>::new());
        assert_eq!(plan.before(99), Vec::<i32>::new());
    }

    #[test]
    fn undecided_lines_wait_or_are_not_reached() {
        let opened = |state: &str| -> StepRow {
            (
                "OPENED".into(),
                None,
                Some(Uuid::nil()),
                Some("TSK-2026-000001".into()),
                Some(state.into()),
                DateTime::<Utc>::MIN_UTC,
            )
        };
        let outcomes = |first: StepRow| {
            let mut first = Some(first);
            steps_of(&plan(), |line| if line == 0 { first.take() } else { None })
                .into_iter()
                .map(|step| step.outcome)
                .collect::<Vec<_>>()
        };
        use TaskRuleStepOutcome::{NotReached, Opened, Waiting};
        assert_eq!(
            outcomes(opened("OPEN")),
            vec![Opened, Waiting, Waiting, Waiting]
        );
        assert_eq!(
            outcomes(opened("CANCELLED")),
            vec![Opened, NotReached, NotReached, NotReached]
        );
    }

    #[test]
    fn progress_counts_what_may_still_open_and_nothing_cancelled() {
        let step = |outcome: &str, state: Option<&str>| -> StepRow {
            (
                outcome.into(),
                None,
                state.map(|_| Uuid::nil()),
                None,
                state.map(Into::into),
                DateTime::<Utc>::MIN_UTC,
            )
        };
        let of = |mut decided: HashMap<i32, StepRow>| {
            counted(&steps_of(&plan(), |line| decided.remove(&line)))
        };
        let first = |state| step("OPENED", Some(state));
        assert_eq!(of([(0, first("OPEN"))].into()), (0, 4));
        assert_eq!(of([(0, first("CANCELLED"))].into()), (0, 0));
        // Line 2 opens nothing, line 1 is done, line 3 waits no longer and is open.
        let all = [
            (0, first("DONE")),
            (1, first("DONE")),
            (2, step("CONDITION_FALSE", None)),
            (3, first("IN_PROGRESS")),
        ];
        assert_eq!(of(all.into()), (2, 3));
    }
}
