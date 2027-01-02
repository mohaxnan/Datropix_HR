//! `/v1/tasks*`, `/v1/task-series/*`, `/v1/task-templates*`, `/v1/task-rules*` (T-0148, UX spec
//! 11). Thin HTTP layer: every rule (who may read / act, D6 assignment limits, Rule P, audit) lives
//! in the `tasks` crate. Every endpoint needs an authenticated caller.
//!
//! [`ApiRecords`] is the tasks crate's `RecordReader`: it reads a linked record by calling the
//! owning module's own `get` service WITH THE CALLER'S RIGHTS; any refusal is "no access" (D3).

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{CivilDate, PageRequest, SystemClock, TenantContext};
use serde::{Deserialize, Serialize};
use tasks::Tasks;
use tasks::model::{
    NewTaskInput, Task, TaskActionInput, TaskAssigneeOptions, TaskBulkInput, TaskBulkResult,
    TaskChecklistInput, TaskChecklistTickInput, TaskComment, TaskCommentInput, TaskCommentPage,
    TaskCommentUpdateInput, TaskDoneInput, TaskDueFilter, TaskEventPage, TaskPage, TaskPriority,
    TaskProgress, TaskProofMode, TaskReassignInput, TaskRecordBrief, TaskRecordFact,
    TaskRecordLine, TaskRecordLink, TaskRecordSummary, TaskRecordType, TaskReport, TaskRule,
    TaskRuleInput, TaskRuleList, TaskRuleRunPage, TaskSeries, TaskSource, TaskState, TaskSummary,
    TaskTemplate, TaskTemplateInput, TaskTemplateList, TaskUpdateInput, TaskView,
};
use tasks::records::{BriefFuture, RecordFuture, RecordReader};
use tasks::runs::RunFilter;
use tasks::tasks::TaskFilter;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

pub(super) fn module(state: &AppState) -> Tasks {
    Tasks::new(
        state.database.clone(),
        Arc::new(SystemClock),
        Arc::new(ApiRecords {
            state: state.clone(),
        }),
    )
}

// --- the record reader --------------------------------------------------------------------------

/// Reads linked records through their modules with the caller's rights.
#[derive(Clone)]
pub struct ApiRecords {
    pub state: AppState,
}

/// The wire code of an enum (`"ACTIVE"` …).
fn code_of<T: Serialize>(value: &T) -> Option<String> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(code)) => Some(code),
        _ => None,
    }
}

fn found(
    link: TaskRecordLink,
    state: Option<String>,
    number: Option<String>,
    facts: Vec<TaskRecordFact>,
) -> TaskRecordSummary {
    TaskRecordSummary {
        record_type: link.record_type,
        id: link.id,
        access: true,
        state,
        number,
        facts,
        brief: None,
    }
}

impl ApiRecords {
    async fn read(&self, caller: Caller<'_>, link: TaskRecordLink) -> Option<TaskRecordSummary> {
        let state = &self.state;
        let id = link.id;
        Some(match link.record_type {
            TaskRecordType::Request => {
                let detail =
                    approvals::requests::get(&crate::routes::approvals::engine(state), &caller, id)
                        .await
                        .ok()?;
                found(
                    link,
                    code_of(&detail.request.status),
                    None,
                    vec![TaskRecordFact::text(
                        "request_type",
                        detail.request.request_type_code,
                    )],
                )
            }
            TaskRecordType::LeaveRequest => {
                let leave = leave::requests::get(&crate::routes::leave::module(state), &caller, id)
                    .await
                    .ok()?;
                found(
                    link,
                    code_of(&leave.status),
                    None,
                    vec![
                        TaskRecordFact::text("leave_type", leave.leave_type_code),
                        TaskRecordFact::date("start_date", leave.start_date),
                        TaskRecordFact::date("end_date", leave.end_date),
                    ],
                )
            }
            TaskRecordType::Loan => {
                let loan = loans::loans::get(&crate::routes::loans::module(state), &caller, id)
                    .await
                    .ok()?;
                found(
                    link,
                    code_of(&loan.status),
                    None,
                    vec![
                        TaskRecordFact::money("principal", loan.principal),
                        TaskRecordFact::text("first_month", loan.first_month),
                    ],
                )
            }
            TaskRecordType::CustodyAssignment => {
                let assignment =
                    custody::assignments::get(&crate::routes::custody::module(state), &caller, id)
                        .await
                        .ok()?;
                found(
                    link,
                    code_of(&assignment.status),
                    Some(assignment.asset_code),
                    vec![
                        TaskRecordFact::text("asset", assignment.asset_name),
                        TaskRecordFact::date("assigned_on", assignment.assigned_on),
                    ],
                )
            }
            TaskRecordType::Letter => {
                let letter =
                    letters::letters::get(&crate::routes::letters::module(state), &caller, id)
                        .await
                        .ok()?;
                found(
                    link,
                    code_of(&letter.status),
                    Some(letter.reference),
                    vec![TaskRecordFact::text(
                        "letter_type",
                        code_of(&letter.letter_type).unwrap_or_default(),
                    )],
                )
            }
            TaskRecordType::Violation => {
                let violation = discipline::violations::get(
                    &crate::routes::discipline::module(state),
                    &caller,
                    id,
                )
                .await
                .ok()?;
                // No amount on a violation task (spec 11 §5): the type and the date only.
                found(
                    link,
                    code_of(&violation.status),
                    Some(violation.number().to_string()),
                    vec![
                        TaskRecordFact::text("violation_code", violation.violation_code),
                        TaskRecordFact::date("occurred_on", violation.occurred_on),
                    ],
                )
            }
            TaskRecordType::PayrollRun => {
                let run = payroll::runs::get(&crate::routes::payroll::module(state), &caller, id)
                    .await
                    .ok()?;
                found(
                    link,
                    code_of(&run.status),
                    Some(run.month.clone()),
                    vec![
                        TaskRecordFact::text("month", run.month),
                        TaskRecordFact::money("net_total", run.net_total),
                    ],
                )
            }
            TaskRecordType::EosSettlement => {
                let settlement =
                    eos::settlements::get(&crate::routes::eos::module(state), &caller, id)
                        .await
                        .ok()?;
                found(
                    link,
                    code_of(&settlement.status),
                    None,
                    vec![TaskRecordFact::date(
                        "last_working_day",
                        settlement.last_working_day,
                    )],
                )
            }
            // No reader yet (documents, employees): the link only.
            TaskRecordType::IdentityDocument | TaskRecordType::Employee => return None,
        })
    }
}

impl RecordReader for ApiRecords {
    fn summary<'a>(&'a self, caller: Caller<'a>, link: TaskRecordLink) -> RecordFuture<'a> {
        Box::pin(async move {
            self.read(caller, link)
                .await
                .unwrap_or_else(|| TaskRecordSummary::no_access(link))
        })
    }

    fn request_brief<'a>(&'a self, tenant: TenantContext, request_id: Uuid) -> BriefFuture<'a> {
        Box::pin(async move {
            let engine = crate::routes::approvals::engine(&self.state);
            // A failure is "nothing to show", as for the record itself; it is logged where it happens.
            let brief = reports::request_print::brief(&engine, &tenant, request_id)
                .await
                .ok()??;
            let lines = brief.lines.into_iter().map(|line| {
                let ([label_ar, value_ar], [label_en, value_en]) = (line.ar, line.en);
                TaskRecordLine {
                    label_ar,
                    label_en,
                    value_ar,
                    value_en,
                }
            });
            Some(TaskRecordBrief {
                title_ar: brief.title_ar,
                title_en: brief.title_en,
                lines: lines.collect(),
            })
        })
    }
}

// --- paths and queries --------------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct TaskPath {
    pub task_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ChecklistItemPath {
    pub task_id: Uuid,
    pub item_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct CommentPath {
    pub task_id: Uuid,
    pub comment_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SeriesPath {
    pub series_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct TemplatePath {
    pub template_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct RulePath {
    pub rule_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TaskQuery {
    #[param(inline)]
    pub view: Option<TaskView>,
    #[param(inline)]
    pub state: Option<TaskState>,
    /// Also DONE and CANCELLED tasks (ignored when `state` is given).
    pub include_closed: Option<bool>,
    #[param(inline)]
    pub source: Option<TaskSource>,
    #[param(inline)]
    pub priority: Option<TaskPriority>,
    /// OVERDUE, TODAY, THIS_WEEK (today + 6 days) or NONE (no due date), in the company's timezone.
    #[param(inline)]
    pub due: Option<TaskDueFilter>,
    #[param(value_type = Option<String>, format = Date)]
    pub due_from: Option<CivilDate>,
    #[param(value_type = Option<String>, format = Date)]
    pub due_to: Option<CivilDate>,
    pub assignee_membership_id: Option<Uuid>,
    /// Only tasks waiting in a role pool (nobody took them).
    pub pool_only: Option<bool>,
    pub subject_employee_id: Option<Uuid>,
    /// Tasks whose subject employee works in this legal entity.
    pub legal_entity_id: Option<Uuid>,
    #[param(inline)]
    pub proof_mode: Option<TaskProofMode>,
    /// With `record_id`, the tasks linked to one record (the «المهام المرتبطة» panel).
    #[param(inline)]
    pub record_type: Option<TaskRecordType>,
    pub record_id: Option<Uuid>,
    /// Title, task number (`TSK-…`) or subject name; 1–100 characters.
    pub q: Option<String>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TaskPageQuery {
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AssigneeQuery {
    /// Name or employee code, 1–100 characters.
    pub q: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TaskReportQuery {
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TemplateQuery {
    pub include_archived: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct RuleQuery {
    /// Only the rules that act on an approved request of this type (rules for every type, and of its
    /// module's own event such as LEAVE_APPROVED, included).
    pub request_type_code: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct RuleRunQuery {
    pub rule_id: Option<Uuid>,
    /// The request the event was about.
    pub source_ref: Option<Uuid>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TaskProgressQuery {
    /// The approval request.
    pub request_id: Uuid,
}

// --- tasks --------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/tasks",
    tag = "tasks",
    operation_id = "listTasks",
    params(TaskQuery),
    responses(
        (status = 200, description = "One page of tasks.", body = TaskPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_tasks(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<TaskQuery>,
) -> Result<ApiJson<TaskPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = TaskFilter {
        view: query.view,
        state: query.state,
        include_closed: query.include_closed.unwrap_or(false),
        source: query.source,
        priority: query.priority,
        due: query.due,
        due_from: query.due_from,
        due_to: query.due_to,
        assignee_membership_id: query.assignee_membership_id,
        pool_only: query.pool_only.unwrap_or(false),
        subject_employee_id: query.subject_employee_id,
        legal_entity_id: query.legal_entity_id,
        proof_mode: query.proof_mode,
        record_type: query.record_type,
        record_id: query.record_id,
        q: query.q,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::tasks::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks",
    tag = "tasks",
    operation_id = "createTask",
    request_body = NewTaskInput,
    responses(
        (status = 201, description = "The new task; the assignee (or every pool member) is notified (TASK_ASSIGNED).", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<NewTaskInput>,
) -> Result<(StatusCode, ApiJson<Task>), ApiError> {
    let caller = caller(&state, principal);
    let task = tasks::tasks::create(&module(&state), &caller, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(task)))
}

#[utoipa::path(
    get,
    path = "/v1/tasks/summary",
    tag = "tasks",
    operation_id = "getTaskSummary",
    responses(
        (status = 200, description = "Counts for the attention chips, the nav badge and the Today tiles.", body = TaskSummary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_task_summary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<TaskSummary>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::tasks::summary(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/tasks/assignees",
    tag = "tasks",
    operation_id = "listTaskAssignees",
    params(AssigneeQuery),
    responses(
        (status = 200, description = "The people (and role pools) the caller may give a task to.", body = TaskAssigneeOptions),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_task_assignees(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AssigneeQuery>,
) -> Result<ApiJson<TaskAssigneeOptions>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::tasks::assignees(&module(&state), &caller, query.q.as_deref()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/tasks/report",
    tag = "tasks",
    operation_id = "getTaskReport",
    params(TaskReportQuery),
    responses(
        (status = 200, description = "Figures of the period and the tasks closed without proof.", body = TaskReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_task_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<TaskReportQuery>,
) -> Result<ApiJson<TaskReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::report::report(&module(&state), &caller, query.from, query.to).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/bulk",
    tag = "tasks",
    operation_id = "bulkUpdateTasks",
    request_body = TaskBulkInput,
    responses(
        (status = 200, description = "One result per id.", body = TaskBulkResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn bulk_update_tasks(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TaskBulkInput>,
) -> Result<ApiJson<TaskBulkResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::bulk(&module(&state), &caller, &meta, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/tasks/{task_id}",
    tag = "tasks",
    operation_id = "getTask",
    params(TaskPath),
    responses(
        (status = 200, description = "The task with its checklist, linked record summary and the actions the caller may take.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::tasks::get(&module(&state), &caller, path.task_id).await?,
    ))
}

#[utoipa::path(
    patch,
    path = "/v1/tasks/{task_id}",
    tag = "tasks",
    operation_id = "updateTask",
    params(TaskPath),
    request_body = TaskUpdateInput,
    responses(
        (status = 200, description = "The edited task.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskUpdateInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::tasks::update(&module(&state), &caller, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/take",
    tag = "tasks",
    operation_id = "takeTask",
    params(TaskPath),
    request_body = TaskActionInput,
    responses(
        (status = 200, description = "The task, now assigned to the caller.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn take_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskActionInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::take(&module(&state), &caller, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/start",
    tag = "tasks",
    operation_id = "startTask",
    params(TaskPath),
    request_body = TaskActionInput,
    responses(
        (status = 200, description = "The task, IN_PROGRESS.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn start_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskActionInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::start(&module(&state), &caller, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/wait",
    tag = "tasks",
    operation_id = "waitTask",
    params(TaskPath),
    request_body = TaskActionInput,
    responses(
        (status = 200, description = "The task, WAITING.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn wait_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskActionInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::wait(&module(&state), &caller, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/done",
    tag = "tasks",
    operation_id = "completeTask",
    params(TaskPath),
    request_body = TaskDoneInput,
    responses(
        (status = 200, description = "The task, DONE (closed_as SELF); the creator is notified (TASK_DONE).", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn complete_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskDoneInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::done(&module(&state), &caller, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/reopen",
    tag = "tasks",
    operation_id = "reopenTask",
    params(TaskPath),
    request_body = TaskActionInput,
    responses(
        (status = 200, description = "The task, OPEN again.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reopen_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskActionInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::reopen(&module(&state), &caller, &meta, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/cancel",
    tag = "tasks",
    operation_id = "cancelTask",
    params(TaskPath),
    request_body = TaskActionInput,
    responses(
        (status = 200, description = "The task, CANCELLED; the assignee is notified (TASK_CANCELLED).", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskActionInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::cancel(&module(&state), &caller, &meta, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/close-unproven",
    tag = "tasks",
    operation_id = "closeTaskUnproven",
    params(TaskPath),
    request_body = TaskActionInput,
    responses(
        (status = 200, description = "The task, DONE (closed_as UNPROVEN).", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn close_task_unproven(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskActionInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::close_unproven(&module(&state), &caller, &meta, path.task_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/remind",
    tag = "tasks",
    operation_id = "remindTask",
    params(TaskPath),
    request_body = TaskActionInput,
    responses(
        (status = 200, description = "The task (`last_reminded_at` set).", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn remind_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskActionInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::remind(&module(&state), &caller, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/reassign",
    tag = "tasks",
    operation_id = "reassignTask",
    params(TaskPath),
    request_body = TaskReassignInput,
    responses(
        (status = 200, description = "The reassigned task; the new and the old assignee are notified.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reassign_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskReassignInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::actions::reassign(&module(&state), &caller, &meta, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/tasks/{task_id}/checklist",
    tag = "tasks",
    operation_id = "replaceTaskChecklist",
    params(TaskPath),
    request_body = TaskChecklistInput,
    responses(
        (status = 200, description = "The task with the new checklist.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn replace_task_checklist(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskChecklistInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::checklist::replace(&module(&state), &caller, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    patch,
    path = "/v1/tasks/{task_id}/checklist/{item_id}",
    tag = "tasks",
    operation_id = "tickTaskChecklistItem",
    params(ChecklistItemPath),
    request_body = TaskChecklistTickInput,
    responses(
        (status = 200, description = "The task.", body = Task),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn tick_task_checklist_item(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ChecklistItemPath>,
    ApiJson(input): ApiJson<TaskChecklistTickInput>,
) -> Result<ApiJson<Task>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::checklist::tick(&module(&state), &caller, path.task_id, path.item_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/tasks/{task_id}/comments",
    tag = "tasks",
    operation_id = "listTaskComments",
    params(TaskPath, TaskPageQuery),
    responses(
        (status = 200, description = "Comments, oldest first.", body = TaskCommentPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_task_comments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiQuery(query): ApiQuery<TaskPageQuery>,
) -> Result<ApiJson<TaskCommentPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::comments::list(&module(&state), &caller, path.task_id, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/tasks/{task_id}/comments",
    tag = "tasks",
    operation_id = "addTaskComment",
    params(TaskPath),
    request_body = TaskCommentInput,
    responses(
        (status = 201, description = "The new comment.", body = TaskComment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn add_task_comment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(input): ApiJson<TaskCommentInput>,
) -> Result<(StatusCode, ApiJson<TaskComment>), ApiError> {
    let caller = caller(&state, principal);
    let comment = tasks::comments::add(&module(&state), &caller, path.task_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(comment)))
}

#[utoipa::path(
    patch,
    path = "/v1/tasks/{task_id}/comments/{comment_id}",
    tag = "tasks",
    operation_id = "editTaskComment",
    params(CommentPath),
    request_body = TaskCommentUpdateInput,
    responses(
        (status = 200, description = "The edited comment.", body = TaskComment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn edit_task_comment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<CommentPath>,
    ApiJson(input): ApiJson<TaskCommentUpdateInput>,
) -> Result<ApiJson<TaskComment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::comments::edit(
            &module(&state),
            &caller,
            path.task_id,
            path.comment_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/tasks/{task_id}/comments/{comment_id}",
    tag = "tasks",
    operation_id = "deleteTaskComment",
    params(CommentPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_task_comment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<CommentPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    tasks::comments::delete(&module(&state), &caller, path.task_id, path.comment_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/tasks/{task_id}/events",
    tag = "tasks",
    operation_id = "listTaskEvents",
    params(TaskPath, TaskPageQuery),
    responses(
        (status = 200, description = "The timeline, oldest first.", body = TaskEventPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_task_events(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TaskPath>,
    ApiQuery(query): ApiQuery<TaskPageQuery>,
) -> Result<ApiJson<TaskEventPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::tasks::events(&module(&state), &caller, path.task_id, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/task-series/{series_id}/stop",
    tag = "tasks",
    operation_id = "stopTaskSeries",
    params(SeriesPath),
    responses(
        (status = 200, description = "The stopped series.", body = TaskSeries),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn stop_task_series(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SeriesPath>,
) -> Result<ApiJson<TaskSeries>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::series::stop(&module(&state), &caller, path.series_id).await?,
    ))
}

// --- templates and rules ------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/task-templates",
    tag = "tasks",
    operation_id = "listTaskTemplates",
    params(TemplateQuery),
    responses(
        (status = 200, description = "Templates by name.", body = TaskTemplateList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_task_templates(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<TemplateQuery>,
) -> Result<ApiJson<TaskTemplateList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::templates::list(
            &module(&state),
            &caller,
            query.include_archived.unwrap_or(false),
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/task-templates",
    tag = "tasks",
    operation_id = "createTaskTemplate",
    request_body = TaskTemplateInput,
    responses(
        (status = 201, description = "The new template.", body = TaskTemplate),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_task_template(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TaskTemplateInput>,
) -> Result<(StatusCode, ApiJson<TaskTemplate>), ApiError> {
    let caller = caller(&state, principal);
    let template = tasks::templates::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(template)))
}

#[utoipa::path(
    put,
    path = "/v1/task-templates/{template_id}",
    tag = "tasks",
    operation_id = "updateTaskTemplate",
    params(TemplatePath),
    request_body = TaskTemplateInput,
    responses(
        (status = 200, description = "The edited template.", body = TaskTemplate),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_task_template(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TemplatePath>,
    ApiJson(input): ApiJson<TaskTemplateInput>,
) -> Result<ApiJson<TaskTemplate>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::templates::update(&module(&state), &caller, &meta, path.template_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/task-templates/{template_id}/archive",
    tag = "tasks",
    operation_id = "archiveTaskTemplate",
    params(TemplatePath),
    responses(
        (status = 200, description = "The archived template.", body = TaskTemplate),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn archive_task_template(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TemplatePath>,
) -> Result<ApiJson<TaskTemplate>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::templates::archive(&module(&state), &caller, &meta, path.template_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/task-rules",
    tag = "tasks",
    operation_id = "listTaskRules",
    params(RuleQuery),
    responses(
        (status = 200, description = "The rules and the event catalog.", body = TaskRuleList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_task_rules(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<RuleQuery>,
) -> Result<ApiJson<TaskRuleList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::rules::list(&module(&state), &caller, query.request_type_code.as_deref()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/task-rule-runs",
    tag = "tasks",
    operation_id = "listTaskRuleRuns",
    params(RuleRunQuery),
    responses(
        (status = 200, description = "One page of runs, newest first.", body = TaskRuleRunPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_task_rule_runs(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<RuleRunQuery>,
) -> Result<ApiJson<TaskRuleRunPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    let filter = RunFilter {
        rule_id: query.rule_id,
        source_ref: query.source_ref,
    };
    Ok(ApiJson(
        tasks::runs::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/task-progress",
    tag = "tasks",
    operation_id = "getTaskProgress",
    params(TaskProgressQuery),
    responses(
        (status = 200, description = "The two numbers.", body = TaskProgress),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_task_progress(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<TaskProgressQuery>,
) -> Result<ApiJson<TaskProgress>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::runs::progress(&module(&state), &caller, query.request_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/task-rules",
    tag = "tasks",
    operation_id = "createTaskRule",
    request_body = TaskRuleInput,
    responses(
        (status = 201, description = "The new rule.", body = TaskRule),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_task_rule(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TaskRuleInput>,
) -> Result<(StatusCode, ApiJson<TaskRule>), ApiError> {
    let caller = caller(&state, principal);
    let rule = tasks::rules::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(rule)))
}

#[utoipa::path(
    put,
    path = "/v1/task-rules/{rule_id}",
    tag = "tasks",
    operation_id = "updateTaskRule",
    params(RulePath),
    request_body = TaskRuleInput,
    responses(
        (status = 200, description = "The edited rule.", body = TaskRule),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_task_rule(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RulePath>,
    ApiJson(input): ApiJson<TaskRuleInput>,
) -> Result<ApiJson<TaskRule>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::rules::update(&module(&state), &caller, &meta, path.rule_id, &input).await?,
    ))
}
