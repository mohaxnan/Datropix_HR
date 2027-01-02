//! The tasks an approval path opens once a request is approved on it (T-0236, migration 0179), picked from
//! the company's list ([`crate::company_tasks`]).
//!
//! A path has at most one rule ([`CHAIN_EVENT`]). [`rule_of`] fills it with the tasks as they are at that
//! moment and the engine runs it like every rule: the same frozen plan, run log and once-per-request key.
//! The rules of the request type ([`crate::rules`]) are untouched and open their tasks beside it.

use std::collections::HashMap;

use access::Caller;
use approvals::config::{PathName, path_names, path_names_of_type};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::company_tasks::{CompanyTask, TaskDef, def_columns, to_def, views};
use crate::rules::{self, RuleRow};
use crate::tasks::company_day;
use crate::{RULE_MANAGE, STATE_CHANGED, Tasks, conflict, field_error, query_failed};

/// The stored event of a path's rule. Not in the catalog: only [`rule_of`] reads such a rule, and its runs
/// are logged under the event that happened, REQUEST_APPROVED.
pub const CHAIN_EVENT: &str = "REQUEST_CHAIN_APPROVED";
pub const CHAIN_TASKS_SET: Action = Action::new("tasks.chain_tasks.set");

/// Tasks of one path (a rule has as many lines).
const TASKS_MAX: usize = 20;
/// What the run log and a task call the rule of a path.
const RULE_NAME: (&str, &str) = ("مهام بعد الموافقة", "Tasks after the approval");

/// An approval path with its tasks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChainTasks {
    pub chain_id: Uuid,
    pub chain_name: String,
    /// The path is in use (not a draft).
    pub chain_active: bool,
    /// In the order they were given; one that is off opens nothing.
    pub tasks: Vec<CompanyTask>,
    /// 0 = nobody ever gave this path tasks.
    pub version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChainTasksList {
    /// Every path of the type, in the order the paths are tried.
    pub items: Vec<ChainTasks>,
}

/// All tasks of a path, in order; empty = none.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ChainTasksInput {
    pub task_ids: Vec<Uuid>,
    /// The `version` the person saw (0 for a path that never had tasks).
    pub version: i32,
}

/// The tasks of rule `rule_id` that are on, in order.
pub(crate) async fn active_tasks(
    tx: &mut TenantTx,
    rule_id: Uuid,
) -> Result<Vec<TaskDef>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        def_columns!(),
        " FROM approval_chain_tasks u JOIN company_tasks c ON c.tenant_id = u.tenant_id AND c.id = u.company_task_id \
         WHERE u.tenant_id = $1 AND u.rule_id = $2 AND c.active ORDER BY u.position"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(rule_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the tasks of a path"))?;
    rows.iter()
        .map(to_def)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode company task"))
}

/// The rule of path `chain_id` with one line per task that is on, as the tasks are now; `None` when the
/// path opens nothing. No permission check (the engine).
pub(crate) async fn rule_of(
    tx: &mut TenantTx,
    chain_id: Uuid,
) -> Result<Option<RuleRow>, AppError> {
    let Some(mut rule) = rules::of_chain(tx, chain_id).await? else {
        return Ok(None);
    };
    // A removed path opens nothing, also for a request that still waited on it.
    if path_names(tx, &[chain_id]).await?.is_empty() {
        return Ok(None);
    }
    rule.lines = active_tasks(tx, rule.id)
        .await?
        .into_iter()
        .map(|task| rules::simple_line(task.name_ar, task.details, task.assignee, task.due_days))
        .collect();
    Ok((!rule.lines.is_empty()).then_some(rule))
}

/// `paths` with their tasks, in the order given.
async fn with_tasks(
    tx: &mut TenantTx,
    paths: Vec<PathName>,
    today: NaiveDate,
) -> Result<Vec<ChainTasks>, AppError> {
    let chains: Vec<Uuid> = paths.iter().map(|path| path.chain_id).collect();
    let versions: Vec<(Uuid, i32)> = sqlx::query_as(
        "SELECT chain_id, version FROM task_rules WHERE tenant_id = $1 AND chain_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&chains)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the rules of paths"))?;
    let versions: HashMap<Uuid, i32> = versions.into_iter().collect();
    let rows = sqlx::query(concat!(
        "SELECT r.chain_id, ",
        def_columns!(),
        " FROM approval_chain_tasks u JOIN task_rules r ON r.tenant_id = u.tenant_id AND r.id = u.rule_id \
         JOIN company_tasks c ON c.tenant_id = u.tenant_id AND c.id = u.company_task_id \
         WHERE u.tenant_id = $1 AND r.chain_id = ANY($2) ORDER BY r.chain_id, u.position"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&chains)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the tasks of paths"))?;
    let mut of: Vec<Uuid> = Vec::with_capacity(rows.len());
    let mut defs: Vec<TaskDef> = Vec::with_capacity(rows.len());
    for row in &rows {
        of.push(
            row.try_get("chain_id")
                .map_err(query_failed("decode the path of a task"))?,
        );
        defs.push(to_def(row).map_err(query_failed("decode company task"))?);
    }
    let mut tasks: HashMap<Uuid, Vec<CompanyTask>> = HashMap::new();
    for (chain, task) in of.into_iter().zip(views(tx, defs, today).await?) {
        tasks.entry(chain).or_default().push(task);
    }
    Ok(paths
        .into_iter()
        .map(|path| ChainTasks {
            tasks: tasks.remove(&path.chain_id).unwrap_or_default(),
            version: versions.get(&path.chain_id).copied().unwrap_or(0),
            chain_id: path.chain_id,
            chain_name: path.name,
            chain_active: path.active,
        })
        .collect())
}

/// Every path of a request type with its tasks (`tasks.rule.manage`). 404 for an unknown type. Paths that
/// belong to one record (a pay group) are not listed, as in the paths of the type.
pub async fn list(
    module: &Tasks,
    caller: &Caller<'_>,
    request_type_id: Uuid,
) -> Result<ChainTasksList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let paths = path_names_of_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let today = company_day(&mut tx, module.clock.now()).await?.today;
    let items = with_tasks(&mut tx, paths, today).await?;
    tx.commit().await?;
    Ok(ChainTasksList { items })
}

/// Gives a path its tasks, all at once (`tasks.rule.manage`); counts for the requests approved from now on.
/// 404 for an unknown path; 409 `version` STATE_CHANGED when somebody else gave it tasks meanwhile.
/// Audited.
pub async fn set(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    chain_id: Uuid,
    input: &ChainTasksInput,
) -> Result<ChainTasks, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let path = path_names(&mut tx, &[chain_id])
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    check_tasks(&mut tx, &input.task_ids).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let made = sqlx::query(
        "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, chain_id, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, '[]', $5, $6) ON CONFLICT (tenant_id, chain_id) DO NOTHING",
    )
    .bind(tenant)
    .bind(CHAIN_EVENT)
    .bind(RULE_NAME.0)
    .bind(RULE_NAME.1)
    .bind(chain_id)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("insert the rule of a path"))?
    .rows_affected()
        > 0;
    // A second person waits here and then reads the version the first one left.
    let (rule_id, version): (Uuid, i32) = sqlx::query_as(
        "SELECT id, version FROM task_rules WHERE tenant_id = $1 AND chain_id = $2 FOR UPDATE",
    )
    .bind(tenant)
    .bind(chain_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("lock the rule of a path"))?;
    if input.version != if made { 0 } else { version } {
        return Err(conflict(
            "The tasks of this path changed in the meantime; reload them.",
            "version",
            STATE_CHANGED,
        ));
    }
    let before: Vec<Uuid> = sqlx::query_scalar(
        "SELECT company_task_id FROM approval_chain_tasks WHERE tenant_id = $1 AND rule_id = $2 ORDER BY position",
    )
    .bind(tenant)
    .bind(rule_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the tasks of a path"))?;
    sqlx::query("DELETE FROM approval_chain_tasks WHERE tenant_id = $1 AND rule_id = $2")
        .bind(tenant)
        .bind(rule_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("clear the tasks of a path"))?;
    put_tasks(&mut tx, rule_id, &input.task_ids).await?;
    if !made {
        sqlx::query("UPDATE task_rules SET version = version + 1 WHERE tenant_id = $1 AND id = $2")
            .bind(tenant)
            .bind(rule_id)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("count the change of a path's tasks"))?;
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: CHAIN_TASKS_SET,
            entity_type: "approval_chain",
            entity_id: Some(chain_id),
            before: Some(json!({ "task_ids": before })),
            after: Some(json!({ "task_ids": input.task_ids })),
        },
    )
    .await?;
    let today = company_day(&mut tx, module.clock.now()).await?.today;
    let item = with_tasks(&mut tx, vec![path], today)
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(item)
}

/// [`approvals::ChainPart`]: a copied path brings its tasks along, a removed one gives them up (so that a task used nowhere
/// else can be taken off the list).
#[derive(Debug, Clone, Copy, Default)]
pub struct PathTasks;

impl approvals::ChainPart for PathTasks {
    fn copied<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        from: Uuid,
        to: Uuid,
        by: Uuid,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let tenant = *tx.tenant().tenant_id.as_uuid();
            let tasks: Vec<Uuid> = sqlx::query_scalar(
                "SELECT u.company_task_id FROM approval_chain_tasks u \
                 JOIN task_rules r ON r.tenant_id = u.tenant_id AND r.id = u.rule_id \
                 JOIN company_tasks c ON c.tenant_id = u.tenant_id AND c.id = u.company_task_id \
                 WHERE u.tenant_id = $1 AND r.chain_id = $2 AND c.removed_at IS NULL \
                 ORDER BY u.position FOR SHARE OF c",
            )
            .bind(tenant)
            .bind(from)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read the tasks of a path"))?;
            if tasks.is_empty() {
                return Ok(());
            }
            let rule_id: Uuid = sqlx::query_scalar(
                "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, chain_id, created_by_membership_id) \
                 VALUES ($1, $2, $3, $4, '[]', $5, $6) RETURNING id",
            )
            .bind(tenant)
            .bind(CHAIN_EVENT)
            .bind(RULE_NAME.0)
            .bind(RULE_NAME.1)
            .bind(to)
            .bind(by)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("insert the rule of a path"))?;
            put_tasks(tx, rule_id, &tasks).await
        })
    }

    fn removed<'a>(&'a self, tx: &'a mut TenantTx, chain_id: Uuid) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            sqlx::query(
                "DELETE FROM approval_chain_tasks u USING task_rules r \
                 WHERE u.tenant_id = $1 AND r.tenant_id = $1 AND r.id = u.rule_id AND r.chain_id = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(chain_id)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("clear the tasks of a path"))?;
            Ok(())
        })
    }
}

/// Writes the tasks of a rule that has none, in this order.
async fn put_tasks(tx: &mut TenantTx, rule_id: Uuid, tasks: &[Uuid]) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO approval_chain_tasks (tenant_id, rule_id, company_task_id, position) \
         SELECT $1, $2, t.id, (t.place - 1)::integer FROM unnest($3::uuid[]) WITH ORDINALITY AS t (id, place)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(rule_id)
    .bind(tasks)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write the tasks of a path"))?;
    Ok(())
}

/// 400 `task_ids` TOO_MANY, `task_ids[i]` DUPLICATE or NOT_FOUND (also a removed task). The tasks stay
/// locked until the commit, so none is removed while a path takes it.
async fn check_tasks(tx: &mut TenantTx, ids: &[Uuid]) -> Result<(), AppError> {
    if ids.len() > TASKS_MAX {
        return Err(crate::invalid("task_ids", "TOO_MANY"));
    }
    let known: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM company_tasks WHERE tenant_id = $1 AND id = ANY($2) AND removed_at IS NULL \
         ORDER BY id FOR SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock the tasks of a path"))?;
    let problems: Vec<kernel::FieldError> = ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let code = if ids[..index].contains(id) {
                "DUPLICATE"
            } else if !known.contains(id) {
                "NOT_FOUND"
            } else {
                return None;
            };
            Some(field_error(format!("task_ids[{index}]"), code))
        })
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}
