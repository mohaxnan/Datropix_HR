//! The company's own list of tasks (T-0209, migration 0179): each has a name, the module it is listed
//! under and at most one assignee, a person or a role. An approval path picks from this list
//! ([`crate::chain_tasks`]) and keeps only which task it picked, so changing the assignee here counts for
//! every path, for the tasks opened from then on; a task that is open already keeps who does it.
//!
//! Nothing here is a fixed catalogue: [`READY`] are examples, inserted once per company, which it changes,
//! switches off or removes like its own. A removed task keeps its row, so a ready one does not come back.
//!
//! Every service opens the caller's tenant transaction and checks `tasks.rule.manage` first.

use std::collections::HashMap;

use access::Caller;
use approvals::config::{PathName, path_names, requests_wait_on};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, TenantContext, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::doers::{DoerIds, Doers, TaskDoer};
use crate::model::{CompanyTaskModule, TaskAssigneeKind, TaskAssigneeSpec};
use crate::tasks::{DETAILS_MAX, TITLE_MAX, TITLE_MIN, company_day};
use crate::{
    RULE_MANAGE, STATE_CHANGED, Tasks, conflict, field_error, invalid, optional_text, query_failed,
    required_text,
};

pub const TASK_ADDED: Action = Action::new("tasks.company_task.create");
pub const TASK_CHANGED: Action = Action::new("tasks.company_task.update");
pub const TASK_SWITCHED: Action = Action::new("tasks.company_task.set_active");
pub const TASK_REMOVED: Action = Action::new("tasks.company_task.remove");

/// 409 `task`: the task stands on an approval path.
pub const IN_USE: &str = "IN_USE";
/// Requests still wait on a removed path that opens the task.
pub const WAITING_REQUESTS: &str = "WAITING_REQUESTS";
/// 409 `role_code`: a company task gives its work to the role.
pub const ROLE_ON_TASK: &str = "ROLE_ON_TASK";
/// Due days of a task that says nothing about them.
const DUE_DAYS: i32 = 3;
const DUE_DAYS_MAX: i32 = 365;
/// Who does a ready task until the company says otherwise.
const READY_ROLE: &str = "hr_admin";

/// (seed code, module, Arabic name, English name, due days).
type Ready = (
    &'static str,
    CompanyTaskModule,
    &'static str,
    &'static str,
    i32,
);

/// The examples a company starts with (our own wording).
const READY: [Ready; 9] = [
    (
        "ticket_book",
        CompanyTaskModule::Tickets,
        "حجز التذكرة وإرسالها للموظف",
        "Book the ticket and send it to the employee",
        2,
    ),
    (
        "ticket_settle",
        CompanyTaskModule::Tickets,
        "سداد قيمة التذكرة لمكتب السفر",
        "Settle the ticket with the travel agency",
        5,
    ),
    (
        "visa_exit_return",
        CompanyTaskModule::Visas,
        "استخراج تأشيرة السفر والعودة للموظف",
        "Obtain the employee's travel and return visa",
        3,
    ),
    (
        "trip_advance",
        CompanyTaskModule::Trips,
        "تسليم الموظف مصروف الرحلة",
        "Give the employee the money for the trip",
        2,
    ),
    (
        "loan_transfer",
        CompanyTaskModule::Loans,
        "تحويل مبلغ السلفة للموظف",
        "Transfer the loan to the employee",
        3,
    ),
    (
        "expense_repay",
        CompanyTaskModule::Expenses,
        "ردّ ما دفعه الموظف عن الشركة",
        "Repay what the employee paid for the company",
        5,
    ),
    (
        "letter_hand_over",
        CompanyTaskModule::Letters,
        "ختم الخطاب وتسليمه لصاحبه",
        "Stamp the letter and hand it over",
        2,
    ),
    (
        "violation_file",
        CompanyTaskModule::Discipline,
        "توثيق ما حدث في ملف الموظف",
        "Document what happened in the employee's file",
        3,
    ),
    (
        "insurance_update",
        CompanyTaskModule::Insurance,
        "تحديث بيانات الموظف في التأمينات",
        "Update the employee's record at the social insurance",
        5,
    ),
];

// --- shapes -------------------------------------------------------------------------------------

/// An approval path that opens the task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CompanyTaskUse {
    pub chain_id: Uuid,
    pub chain_name: String,
    /// The path is in use (not a draft).
    pub chain_active: bool,
    pub request_type_id: Uuid,
    pub request_type_name_ar: String,
    pub request_type_name_en: String,
}

/// One task of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CompanyTask {
    pub id: Uuid,
    pub module: CompanyTaskModule,
    pub name_ar: String,
    pub name_en: String,
    /// What to do; whoever gets the task reads it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub details: Option<String>,
    /// Due so many days after the approval.
    pub due_days: i32,
    pub assignee: TaskDoer,
    /// Off: it stays on its paths and opens nothing.
    pub active: bool,
    /// One of the examples the company started with.
    pub ready_made: bool,
    /// The approval paths that open it.
    pub used_by: Vec<CompanyTaskUse>,
    pub updated_at: Timestamp,
    pub version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CompanyTaskList {
    /// By module, in the order of its codes, then by name.
    pub items: Vec<CompanyTask>,
}

/// A new task, or the new content of one (`version` required then).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CompanyTaskInput {
    pub module: CompanyTaskModule,
    pub name_ar: String,
    pub name_en: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub due_days: Option<i32>,
    /// `null` = nobody yet: the task may stand on a path and opens for the stand-in role. Never left out, so
    /// an edit does not clear it by accident.
    #[serde(deserialize_with = "Option::deserialize")]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee: Option<TaskAssigneeSpec>,
    #[serde(default)]
    pub version: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CompanyTaskActiveInput {
    pub active: bool,
    pub version: i32,
}

// --- rows ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskDef {
    pub id: Uuid,
    module: CompanyTaskModule,
    pub name_ar: String,
    pub name_en: String,
    pub details: Option<String>,
    pub due_days: i32,
    pub assignee: TaskAssigneeSpec,
    pub active: bool,
    ready_made: bool,
    version: i32,
    updated_at: DateTime<Utc>,
}

/// The columns [`to_def`] reads, of `company_tasks c`.
macro_rules! def_columns {
    () => {
        "c.id, c.module, c.name_ar, c.name_en, c.details, c.due_days, c.assignee_kind, c.assignee_membership_id, \
         c.assignee_role_id, c.active, c.seed_code IS NOT NULL AS ready_made, c.version, c.updated_at"
    };
}
pub(crate) use def_columns;

pub(crate) fn to_def(row: &PgRow) -> Result<TaskDef, sqlx::Error> {
    let module: String = row.try_get("module")?;
    let kind: String = row.try_get("assignee_kind")?;
    Ok(TaskDef {
        id: row.try_get("id")?,
        // A module of a later release is listed with the general tasks.
        module: CompanyTaskModule::from_db(&module).unwrap_or(CompanyTaskModule::General),
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        details: row.try_get("details")?,
        due_days: row.try_get("due_days")?,
        assignee: TaskAssigneeSpec {
            kind: TaskAssigneeKind::from_db(&kind)
                .ok_or_else(|| sqlx::Error::Decode("company task assignee".into()))?,
            membership_id: row.try_get("assignee_membership_id")?,
            role_id: row.try_get("assignee_role_id")?,
        },
        active: row.try_get("active")?,
        ready_made: row.try_get("ready_made")?,
        version: row.try_get("version")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// The task `id`, locked until the commit; `None` when unknown or removed. Whoever puts it on a path
/// locks it too ([`crate::chain_tasks::set`]), so it is not removed meanwhile.
async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<Option<TaskDef>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        def_columns!(),
        " FROM company_tasks c WHERE c.tenant_id = $1 AND c.id = $2 AND c.removed_at IS NULL FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock company task"))?;
    row.as_ref()
        .map(to_def)
        .transpose()
        .map_err(query_failed("decode company task"))
}

/// The paths that open each of `tasks`.
async fn uses(
    tx: &mut TenantTx,
    tasks: &[Uuid],
) -> Result<HashMap<Uuid, Vec<CompanyTaskUse>>, AppError> {
    let pairs: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT u.company_task_id, r.chain_id FROM approval_chain_tasks u \
         JOIN task_rules r ON r.tenant_id = u.tenant_id AND r.id = u.rule_id \
         WHERE u.tenant_id = $1 AND u.company_task_id = ANY($2) AND r.chain_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(tasks)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read where company tasks are used"))?;
    let mut chains: Vec<Uuid> = pairs.iter().map(|(_, chain)| *chain).collect();
    chains.sort_unstable();
    chains.dedup();
    let mut found: HashMap<Uuid, Vec<CompanyTaskUse>> = HashMap::new();
    for path in path_names(tx, &chains).await? {
        for (task, _) in pairs.iter().filter(|(_, chain)| *chain == path.chain_id) {
            found.entry(*task).or_default().push(use_of(&path));
        }
    }
    Ok(found)
}

fn use_of(path: &PathName) -> CompanyTaskUse {
    CompanyTaskUse {
        chain_id: path.chain_id,
        chain_name: path.name.clone(),
        chain_active: path.active,
        request_type_id: path.request_type_id,
        request_type_name_ar: path.type_name_ar.clone(),
        request_type_name_en: path.type_name_en.clone(),
    }
}

/// The tasks as the API shows them, in the order given.
pub(crate) async fn views(
    tx: &mut TenantTx,
    defs: Vec<TaskDef>,
    today: NaiveDate,
) -> Result<Vec<CompanyTask>, AppError> {
    let ids: Vec<Uuid> = defs.iter().map(|def| def.id).collect();
    let doers: Vec<DoerIds> = defs.iter().map(|def| doer_of(&def.assignee)).collect();
    let names = Doers::load(tx, &doers, today).await?;
    let used = uses(tx, &ids).await?;
    Ok(defs
        .into_iter()
        .map(|def| CompanyTask {
            id: def.id,
            module: def.module,
            name_ar: def.name_ar,
            name_en: def.name_en,
            details: def.details,
            due_days: def.due_days,
            assignee: names.name(doer_of(&def.assignee)),
            active: def.active,
            ready_made: def.ready_made,
            used_by: used.get(&def.id).cloned().unwrap_or_default(),
            updated_at: Timestamp::from_datetime(def.updated_at),
            version: def.version,
        })
        .collect())
}

fn doer_of(spec: &TaskAssigneeSpec) -> DoerIds {
    DoerIds {
        kind: spec.kind,
        person: spec.membership_id,
        role: spec.role_id,
    }
}

async fn view(module: &Tasks, tx: &mut TenantTx, id: Uuid) -> Result<CompanyTask, AppError> {
    let def = lock(tx, id).await?.ok_or_else(AppError::internal)?;
    let today = company_day(tx, module.clock.now()).await?.today;
    views(tx, vec![def], today)
        .await?
        .pop()
        .ok_or_else(AppError::internal)
}

// --- reading ------------------------------------------------------------------------------------

/// Gives the company the ready tasks it never had (idempotent: a changed or removed one stays as it is).
async fn ensure_ready(tx: &mut TenantTx) -> Result<(), AppError> {
    let Some(role) = access::roles::find_role(tx, READY_ROLE).await? else {
        return Ok(());
    };
    for (code, module, name_ar, name_en, due_days) in READY {
        sqlx::query(
            "INSERT INTO company_tasks (tenant_id, seed_code, module, name_ar, name_en, due_days, assignee_kind, \
               assignee_role_id) \
             VALUES ($1, $2, $3, $4, $5, $6, 'ROLE', $7) ON CONFLICT (tenant_id, seed_code) DO NOTHING",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .bind(module.db_value())
        .bind(name_ar)
        .bind(name_en)
        .bind(due_days)
        .bind(role.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("add ready company task"))?;
    }
    Ok(())
}

/// Every task of the company, those that are off included.
pub async fn list(module: &Tasks, caller: &Caller<'_>) -> Result<CompanyTaskList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    ensure_ready(&mut tx).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        def_columns!(),
        " FROM company_tasks c WHERE c.tenant_id = $1 AND c.removed_at IS NULL ORDER BY c.name_ar, c.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list company tasks"))?;
    let mut defs = rows
        .iter()
        .map(to_def)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode company task"))?;
    // Stable: the names keep their order inside a module.
    defs.sort_by_key(|def| {
        CompanyTaskModule::ALL
            .iter()
            .position(|module| *module == def.module)
    });
    let today = company_day(&mut tx, module.clock.now()).await?.today;
    let items = views(&mut tx, defs, today).await?;
    tx.commit().await?;
    Ok(CompanyTaskList { items })
}

// --- writing ------------------------------------------------------------------------------------

/// How a task without an assignee is kept: a person nobody named, whom the stand-in replaces
/// ([`crate::doers`]).
const NOBODY: TaskAssigneeSpec = TaskAssigneeSpec {
    kind: TaskAssigneeKind::Person,
    membership_id: None,
    role_id: None,
};

struct Clean {
    assignee: TaskAssigneeSpec,
    name_ar: String,
    name_en: String,
    details: Option<String>,
    due_days: i32,
}

/// Every problem of `input` at once. `kept` = the assignee the task has now: a person who has left may
/// stay while something else of the task is changed.
async fn clean(
    tx: &mut TenantTx,
    input: &CompanyTaskInput,
    kept: Option<&TaskAssigneeSpec>,
    today: NaiveDate,
) -> Result<Clean, AppError> {
    let mut problems = Vec::new();
    let name_ar = required_text(
        &input.name_ar,
        "name_ar",
        TITLE_MIN,
        TITLE_MAX,
        &mut problems,
    );
    let name_en = required_text(
        &input.name_en,
        "name_en",
        TITLE_MIN,
        TITLE_MAX,
        &mut problems,
    );
    for (field, name) in [("name_ar", &name_ar), ("name_en", &name_en)] {
        if !crate::templates::placeholders_ok(name) {
            problems.push(field_error(field, "UNKNOWN_PLACEHOLDER"));
        }
    }
    let details = optional_text(
        input.details.as_deref(),
        "details",
        DETAILS_MAX,
        &mut problems,
    );
    let due_days = input.due_days.unwrap_or(DUE_DAYS);
    if !(0..=DUE_DAYS_MAX).contains(&due_days) {
        problems.push(field_error("due_days", "OUT_OF_RANGE"));
    }
    let assignee = input.assignee.unwrap_or(NOBODY);
    let spec = &assignee;
    match spec.kind {
        // `{"kind": "PERSON"}` alone is a person left out by mistake, not "nobody yet".
        _ if input.assignee.is_none() => {}
        TaskAssigneeKind::Person | TaskAssigneeKind::Role => {
            if spec.kind == TaskAssigneeKind::Person && spec.role_id.is_some() {
                problems.push(field_error("assignee.role_id", "NOT_ALLOWED"));
            }
            if spec.kind == TaskAssigneeKind::Role && spec.membership_id.is_some() {
                problems.push(field_error("assignee.membership_id", "NOT_ALLOWED"));
            }
            if kept != Some(spec) || *spec == NOBODY {
                let before = problems.len();
                crate::templates::check_assignee_spec(tx, spec, "assignee", &mut problems).await?;
                if problems.len() == before
                    && let Some(person) = spec.membership_id
                    && !crate::doers::is_there(tx, spec.kind, person, today).await?
                {
                    problems.push(field_error("assignee.membership_id", "HAS_LEFT"));
                }
            }
        }
        _ => problems.push(field_error("assignee.kind", "NOT_ALLOWED")),
    }
    if problems.is_empty() {
        Ok(Clean {
            assignee,
            name_ar,
            name_en,
            details,
            due_days,
        })
    } else {
        Err(AppError::validation(problems))
    }
}

fn changed() -> AppError {
    conflict(
        "The task changed in the meantime; reload it.",
        "version",
        STATE_CHANGED,
    )
}

/// Ids, codes and numbers only: no name and no details.
fn audit_view(def: &TaskDef) -> serde_json::Value {
    json!({
        "module": def.module, "due_days": def.due_days, "active": def.active,
        "assignee_kind": def.assignee.kind, "assignee_membership_id": def.assignee.membership_id,
        "assignee_role_id": def.assignee.role_id,
    })
}

async fn audit_task(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<&TaskDef>,
    after: Option<&TaskDef>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "company_task",
            entity_id: Some(id),
            before: before.map(audit_view),
            after: after.map(audit_view),
        },
    )
    .await?;
    Ok(())
}

/// Adds a task, on from the start. Audited.
pub async fn create(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &CompanyTaskInput,
) -> Result<CompanyTask, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let today = company_day(&mut tx, module.clock.now()).await?.today;
    let clean = clean(&mut tx, input, None, today).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, details, due_days, assignee_kind, \
           assignee_membership_id, assignee_role_id, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.module.db_value())
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(&clean.details)
    .bind(clean.due_days)
    .bind(clean.assignee.kind.db_value())
    .bind(clean.assignee.membership_id)
    .bind(clean.assignee.role_id)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert company task"))?;
    let after = lock(&mut tx, id).await?;
    audit_task(&mut tx, caller, meta, TASK_ADDED, id, None, after.as_ref()).await?;
    let task = view(module, &mut tx, id).await?;
    tx.commit().await?;
    Ok(task)
}

/// The task to change, locked, when it is still the `version` the person saw.
async fn to_change(tx: &mut TenantTx, id: Uuid, version: i32) -> Result<TaskDef, AppError> {
    let current = lock(tx, id).await?.ok_or_else(AppError::not_found)?;
    if current.version != version {
        return Err(changed());
    }
    Ok(current)
}

/// New content of a task; counts for every path it stands on, for the tasks opened from now on. Audited.
pub async fn update(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CompanyTaskInput,
) -> Result<CompanyTask, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let version = input
        .version
        .ok_or_else(|| invalid("version", "REQUIRED"))?;
    let before = to_change(&mut tx, id, version).await?;
    let today = company_day(&mut tx, module.clock.now()).await?.today;
    let clean = clean(&mut tx, input, Some(&before.assignee), today).await?;
    sqlx::query(
        "UPDATE company_tasks SET module = $3, name_ar = $4, name_en = $5, details = $6, due_days = $7, \
           assignee_kind = $8, assignee_membership_id = $9, assignee_role_id = $10, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.module.db_value())
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(&clean.details)
    .bind(clean.due_days)
    .bind(clean.assignee.kind.db_value())
    .bind(clean.assignee.membership_id)
    .bind(clean.assignee.role_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update company task"))?;
    finish(module, tx, caller, meta, TASK_CHANGED, &before).await
}

/// Switches a task off (it stays on its paths and opens nothing) or on again. Audited.
pub async fn set_active(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: CompanyTaskActiveInput,
) -> Result<CompanyTask, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let before = to_change(&mut tx, id, input.version).await?;
    sqlx::query(
        "UPDATE company_tasks SET active = $3, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.active)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("switch company task"))?;
    finish(module, tx, caller, meta, TASK_SWITCHED, &before).await
}

/// Audits the change of `before` and commits.
async fn finish(
    module: &Tasks,
    mut tx: TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    before: &TaskDef,
) -> Result<CompanyTask, AppError> {
    let after = lock(&mut tx, before.id).await?;
    audit_task(
        &mut tx,
        caller,
        meta,
        action,
        before.id,
        Some(before),
        after.as_ref(),
    )
    .await?;
    let task = view(module, &mut tx, before.id).await?;
    tx.commit().await?;
    Ok(task)
}

/// Removes a task from the list. 409 `task` IN_USE while an approval path opens it: take it off the path
/// first, or switch it off. 409 `task` WAITING_REQUESTS while requests still wait on a removed path that opens it.
/// The tasks it opened stay. Its row names nobody any more, so it does not keep a
/// role from being deleted (q0179-1). Audited.
pub async fn remove(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    version: i32,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let before = to_change(&mut tx, id, version).await?;
    let chains: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT r.chain_id FROM approval_chain_tasks u \
         JOIN task_rules r ON r.tenant_id = u.tenant_id AND r.id = u.rule_id \
         WHERE u.tenant_id = $1 AND u.company_task_id = $2 AND r.chain_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("check the use of a company task"))?;
    if !path_names(&mut tx, &chains).await?.is_empty() {
        return Err(conflict(
            "An approval path opens this task. Take it off the path first, or switch the task off.",
            "task",
            IN_USE,
        ));
    }
    if requests_wait_on(&mut tx, &chains).await? {
        return Err(conflict(
            "Requests still wait on a removed approval path that opens this task. Remove it after they are decided, or switch the task off.",
            "task",
            WAITING_REQUESTS,
        ));
    }
    sqlx::query(
        "UPDATE company_tasks SET removed_at = now(), active = false, version = version + 1, \
           assignee_kind = 'PERSON', assignee_membership_id = NULL, assignee_role_id = NULL \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("remove company task"))?;
    audit_task(&mut tx, caller, meta, TASK_REMOVED, id, Some(&before), None).await?;
    tx.commit().await?;
    Ok(())
}

/// What to answer when role `role_code` was not deleted for `error` (q0179-1): 409 `role_code` ROLE_ON_TASK
/// with the name of the company task that gives its work to the role, or `error` as it is. No permission
/// check: `access::editor::delete_role` has asked before it says [`access::editor::ROLE_NAMED`].
pub async fn role_not_deleted(
    module: &Tasks,
    tenant: &TenantContext,
    role_code: &str,
    error: AppError,
) -> Result<AppError, AppError> {
    if !error
        .details
        .iter()
        .any(|detail| detail.code == access::editor::ROLE_NAMED)
    {
        return Ok(error);
    }
    let mut tx = module.database.begin_tenant(tenant).await?;
    let task: Option<(String, String)> = match access::roles::find_role(&mut tx, role_code).await? {
        None => None,
        Some(role) => sqlx::query_as(
            "SELECT name_ar, name_en FROM company_tasks \
             WHERE tenant_id = $1 AND assignee_role_id = $2 AND removed_at IS NULL ORDER BY name_ar, id LIMIT 1",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(role.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("find the task of a role"))?,
    };
    tx.commit().await?;
    Ok(match task {
        None => error,
        Some((name_ar, name_en)) => conflict(
            &format!(
                "The role does the company task \"{name_en}\" ({name_ar}). Give the task to somebody else first."
            ),
            "role_code",
            ROLE_ON_TASK,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ready_tasks_fit_their_table() {
        let mut codes: Vec<&str> = READY.iter().map(|ready| ready.0).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), READY.len());
        for (code, _, name_ar, name_en, due_days) in READY {
            assert!(code.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
            for name in [name_ar, name_en] {
                assert!((TITLE_MIN..=TITLE_MAX).contains(&name.chars().count()));
            }
            assert!((0..=DUE_DAYS_MAX).contains(&due_days));
        }
    }
}
