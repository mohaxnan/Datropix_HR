//! Tasks: the list (MINE / GIVEN / ALL), the counts, one task with what the caller may do, a new
//! manual task (optionally the first of a repeating series) and its edit (spec 11 §1, §3, §4).

use access::{Caller, Grants};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, PageInfo, PageRequest, Timestamp};
use sqlx::Row;
use uuid::Uuid;

use crate::model::{
    NewTaskInput, OPEN_STATES, Task, TaskActions, TaskChecklistItem, TaskDueFilter, TaskEventKind,
    TaskListItem, TaskPage, TaskPriority, TaskProofMode, TaskRecordType, TaskResult, TaskSource,
    TaskState, TaskSummary, TaskUpdateInput, TaskView,
};
use crate::reach::{self, Relation};
use crate::store::{self, NewTask, Refs, TaskRow, task_columns};
use crate::time::{CompanyZone, add_days, company_zone, local_today};
use crate::{
    TASK_CLOSE_UNPROVEN, TASK_CREATE, TASK_READ, Tasks, field_error, invalid, optional_text,
    query_failed, required_text, state_changed,
};

pub(crate) const TITLE_MAX: usize = 200;
pub(crate) const TITLE_MIN: usize = 3;
pub(crate) const DETAILS_MAX: usize = 4000;
pub(crate) const CHECKLIST_MAX_ITEMS: usize = 50;
pub(crate) const CHECKLIST_TEXT_MAX: usize = 200;
/// A closed task may be reopened this many days after it closed.
pub(crate) const REOPEN_DAYS: i64 = 30;
/// One manual reminder per task per this many hours.
pub(crate) const REMIND_HOURS: i64 = 24;
const Q_MAX: usize = 100;
/// At most this many employees match a name search.
const NAME_MATCHES: i64 = 500;
/// At most this many people in the assignee picker.
const ASSIGNEES_MAX: usize = 50;

/// The company's zone and today, read once per transaction.
#[derive(Debug, Clone)]
pub(crate) struct CompanyDay {
    pub zone: CompanyZone,
    pub today: NaiveDate,
    pub now: DateTime<Utc>,
}

pub(crate) async fn company_day(
    tx: &mut TenantTx,
    now: DateTime<Utc>,
) -> Result<CompanyDay, AppError> {
    let settings = tenancy::settings::current_settings(tx).await?;
    let zone = company_zone(&settings.timezone);
    Ok(CompanyDay {
        today: local_today(now, &zone),
        zone,
        now,
    })
}

// --- list ---------------------------------------------------------------------------------------

/// The list filter (spec 11 §1).
#[derive(Debug, Clone, Default)]
pub struct TaskFilter {
    pub view: Option<TaskView>,
    pub state: Option<TaskState>,
    pub include_closed: bool,
    pub source: Option<TaskSource>,
    pub priority: Option<TaskPriority>,
    pub due: Option<TaskDueFilter>,
    pub due_from: Option<CivilDate>,
    pub due_to: Option<CivilDate>,
    pub assignee_membership_id: Option<Uuid>,
    pub pool_only: bool,
    pub subject_employee_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    pub proof_mode: Option<TaskProofMode>,
    pub record_type: Option<TaskRecordType>,
    pub record_id: Option<Uuid>,
    pub q: Option<String>,
}

pub(crate) fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

fn like_pattern(q: &str) -> String {
    let escaped: String = q
        .chars()
        .flat_map(|c| match c {
            '%' | '_' | '\\' => vec!['\\', c],
            other => vec![other],
        })
        .collect();
    format!("%{escaped}%")
}

/// The filters that would tell a person who is only told a result what its row does not show.
fn check_received(filter: &TaskFilter) -> Result<(), AppError> {
    let hidden = [
        ("source", filter.source.is_some()),
        ("priority", filter.priority.is_some()),
        ("due", filter.due.is_some()),
        ("due_from", filter.due_from.is_some()),
        ("due_to", filter.due_to.is_some()),
        (
            "assignee_membership_id",
            filter.assignee_membership_id.is_some(),
        ),
        ("pool_only", filter.pool_only),
        ("subject_employee_id", filter.subject_employee_id.is_some()),
        ("legal_entity_id", filter.legal_entity_id.is_some()),
        ("proof_mode", filter.proof_mode.is_some()),
        ("record_type", filter.record_type.is_some()),
        ("record_id", filter.record_id.is_some()),
    ];
    let problems: Vec<_> = hidden
        .into_iter()
        .filter(|(_, given)| *given)
        .map(|(field, _)| field_error(field, "NOT_ALLOWED"))
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// MINE (default) / GIVEN / RECEIVED need no permission beyond a membership; ALL needs `tasks.task.read`
/// and shows only tasks whose subject the grants cover (company-wide: every task). RECEIVED rows are
/// cut to what a receiver sees, for everyone: searched by title and number, no other filter (422).
pub async fn list(
    module: &Tasks,
    caller: &Caller<'_>,
    filter: TaskFilter,
    page: &PageRequest,
) -> Result<TaskPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let q = filter.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if q.is_some_and(|q| q.chars().count() > Q_MAX) {
        return Err(invalid("q", "TOO_LONG"));
    }
    let view = filter.view.unwrap_or(TaskView::Mine);
    if view == TaskView::Received {
        check_received(&filter)?;
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let day = company_day(&mut tx, module.clock.now()).await?;
    crate::daily::ensure_schedule(&mut tx, day.now).await?;
    let me = caller.principal.membership_id;
    let my_roles = access::pools::roles_of(&mut tx, me).await?;
    let scope = match view {
        TaskView::All => {
            let grants = caller.grants(&mut tx, TASK_READ).await?;
            people::insights::scope_of(&mut tx, &caller.principal, &grants)
                .await?
                .ids()
        }
        TaskView::Mine | TaskView::Given | TaskView::Received => None,
    };
    let mut subjects: Option<Vec<Uuid>> = filter.subject_employee_id.map(|id| vec![id]);
    if let Some(entity) = filter.legal_entity_id {
        let in_entity = people::insights::scope_of(
            &mut tx,
            &caller.principal,
            &Grants::new(vec![access::DataScope::LegalEntity(entity)]),
        )
        .await?
        .ids()
        .unwrap_or_default();
        subjects = Some(match subjects {
            Some(ids) => ids
                .into_iter()
                .filter(|id| in_entity.contains(id))
                .collect(),
            None => in_entity,
        });
    }
    let states: Option<Vec<String>> = match (filter.state, filter.include_closed) {
        (Some(state), _) => Some(vec![state.db_value().to_owned()]),
        // A result exists only on a done task (the query says so).
        (None, _) if view == TaskView::Received => None,
        (None, true) => None,
        (None, false) => Some(OPEN_STATES.iter().map(|s| (*s).to_owned()).collect()),
    };
    let (mut from, mut to) = (
        filter.due_from.map(|d| d.as_naive()),
        filter.due_to.map(|d| d.as_naive()),
    );
    let mut no_date = false;
    let narrow =
        |from: &mut Option<NaiveDate>, to: &mut Option<NaiveDate>, f: NaiveDate, t: NaiveDate| {
            *from = Some(from.map_or(f, |x| x.max(f)));
            *to = Some(to.map_or(t, |x| x.min(t)));
        };
    match filter.due {
        Some(TaskDueFilter::Overdue) => {
            let before = add_days(day.today, -1);
            to = Some(to.map_or(before, |x| x.min(before)));
        }
        Some(TaskDueFilter::Today) => narrow(&mut from, &mut to, day.today, day.today),
        Some(TaskDueFilter::ThisWeek) => {
            narrow(&mut from, &mut to, day.today, add_days(day.today, 6));
        }
        Some(TaskDueFilter::NoDate) => no_date = true,
        None => {}
    }
    let (after_at, after_id) = after.unzip();
    let kept = reach::kept_from(&mut tx, caller).await?;
    // The employee-name search only narrows rows that show the employee to the caller.
    let named: Vec<Uuid> = match q {
        Some(q) if view != TaskView::Received => {
            people::insights::ids_matching_name(&mut tx, q, NAME_MATCHES).await?
        }
        _ => Vec::new(),
    };
    let rows = sqlx::query(concat!(
        "SELECT ",
        task_columns!(),
        " FROM tasks t WHERE t.tenant_id = $1 \
           AND ($2::text = 'ALL' \
                OR ($2 = 'MINE' AND (t.assignee_membership_id = $3 \
                                     OR (t.assignee_membership_id IS NULL AND t.pool_role_id = ANY($4)))) \
                OR ($2 = 'GIVEN' AND t.creator_membership_id = $3 AND t.rule_id IS NULL) \
                OR ($2 = 'RECEIVED' AND t.state = 'DONE' AND $3 = ANY(t.result_receiver_ids))) \
           AND ($5::uuid[] IS NULL OR t.subject_employee_id = ANY($5)) \
           AND ($6::text[] IS NULL OR t.state = ANY($6)) \
           AND ($7::text IS NULL OR t.source = $7) \
           AND ($8::text IS NULL OR t.priority = $8) \
           AND ($9::date IS NULL OR t.due_on >= $9) AND ($10::date IS NULL OR t.due_on <= $10) \
           AND (NOT $11 OR t.due_on IS NULL) \
           AND ($12::uuid IS NULL OR t.assignee_membership_id = $12) \
           AND (NOT $13 OR t.assignee_membership_id IS NULL) \
           AND ($14::uuid[] IS NULL OR t.subject_employee_id = ANY($14)) \
           AND ($15::text IS NULL OR t.proof_mode = $15) \
           AND ($16::text IS NULL OR t.record_type = $16) AND ($17::uuid IS NULL OR t.record_id = $17) \
           AND ($18::text IS NULL OR t.title ILIKE $18 OR t.number ILIKE $18 \
                OR t.subject_employee_id = ANY($22)) \
           AND ($19::timestamptz IS NULL OR (t.created_at, t.id) < ($19, $20)) \
           AND (t.record_id IS NULL OR t.record_id <> ALL($23)) AND (t.source_ref IS NULL OR t.source_ref <> ALL($23)) \
         ORDER BY t.created_at DESC, t.id DESC LIMIT $21"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(view.db_value())
    .bind(me)
    .bind(&my_roles)
    .bind(&scope)
    .bind(&states)
    .bind(filter.source.map(TaskSource::db_value))
    .bind(filter.priority.map(TaskPriority::db_value))
    .bind(from)
    .bind(to)
    .bind(no_date)
    .bind(filter.assignee_membership_id)
    .bind(filter.pool_only)
    .bind(&subjects)
    .bind(filter.proof_mode.map(TaskProofMode::db_value))
    .bind(filter.record_type.map(TaskRecordType::db_value))
    .bind(filter.record_id)
    .bind(q.map(like_pattern))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .bind(&named)
    .bind(&kept)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list tasks"))?;
    let mut rows = rows
        .iter()
        .map(store::to_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let counts = store::checklist_counts(&mut tx, &ids).await?;
    let (mut people, mut roles) = (Vec::new(), Vec::new());
    for row in &rows {
        let (p, r) = row.refs();
        people.extend(p);
        roles.extend(r);
    }
    let refs = Refs::load(&mut tx, &people, &roles, &[]).await?;
    tx.commit().await?;
    let items = rows
        .iter()
        .map(|row| {
            store::list_item(
                row,
                &refs,
                counts.get(&row.id).copied().unwrap_or((0, 0)),
                day.today,
            )
        })
        .map(|item| match view {
            TaskView::Received => only_result_row(item),
            _ => item,
        })
        .collect::<Vec<_>>();
    let page = match (more, rows.last()) {
        (true, Some(last)) => PageInfo::more(format!(
            "{}_{}",
            last.created_at.timestamp_micros(),
            last.id.simple()
        ))
        .map_err(|_| AppError::internal())?,
        _ => PageInfo::last(),
    };
    Ok(TaskPage { items, page })
}

/// The open tasks about one person (T-0210, the first page of his file), newest first. Needs
/// `tasks.task.read` covering him: unlike [`list`], a reader without it gets 403 and not an empty page.
pub async fn open_about(
    module: &Tasks,
    caller: &Caller<'_>,
    employee_id: Uuid,
    page: &PageRequest,
) -> Result<TaskPage, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let grants = caller.grants(&mut tx, TASK_READ).await?;
    if !reach::covers_subject(&mut tx, caller, &grants, Some(employee_id)).await? {
        return Err(crate::forbidden());
    }
    tx.commit().await?;
    let filter = TaskFilter {
        view: Some(TaskView::All),
        subject_employee_id: Some(employee_id),
        ..TaskFilter::default()
    };
    list(module, caller, filter, page).await
}

// --- summary ------------------------------------------------------------------------------------

/// Counts of open tasks for the chips, the nav badge and the Today tiles.
pub async fn summary(module: &Tasks, caller: &Caller<'_>) -> Result<TaskSummary, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let day = company_day(&mut tx, module.clock.now()).await?;
    crate::daily::ensure_schedule(&mut tx, day.now).await?;
    let me = caller.principal.membership_id;
    let my_roles = access::pools::roles_of(&mut tx, me).await?;
    let kept = reach::kept_from(&mut tx, caller).await?;
    let row = sqlx::query(
        "SELECT \
           count(*) FILTER (WHERE mine) AS mine_open, \
           count(*) FILTER (WHERE mine AND due_on < $5) AS mine_overdue, \
           count(*) FILTER (WHERE mine AND due_on = $5) AS mine_due_today, \
           count(*) FILTER (WHERE mine AND assignee_membership_id IS NULL) AS mine_pool, \
           count(*) FILTER (WHERE creator_membership_id = $2 AND rule_id IS NULL) AS given_open \
         FROM (SELECT t.*, (t.assignee_membership_id = $2 \
                            OR (t.assignee_membership_id IS NULL AND t.pool_role_id = ANY($3))) AS mine \
               FROM tasks t WHERE t.tenant_id = $1 AND t.state = ANY($4) \
                 AND (t.record_id IS NULL OR t.record_id <> ALL($6)) \
                 AND (t.source_ref IS NULL OR t.source_ref <> ALL($6))) s",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(me)
    .bind(&my_roles)
    .bind(OPEN_STATES.as_slice())
    .bind(day.today)
    .bind(&kept)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count my tasks"))?;
    let count = |column: &str| -> Result<i64, AppError> {
        row.try_get(column)
            .map_err(query_failed("read task counts"))
    };
    let mut summary = TaskSummary {
        mine_open: count("mine_open")?,
        mine_overdue: count("mine_overdue")?,
        mine_due_today: count("mine_due_today")?,
        mine_pool: count("mine_pool")?,
        given_open: count("given_open")?,
        nav_badge: 0,
        all_open: None,
        all_overdue: None,
        all_pool: None,
    };
    summary.nav_badge = summary.mine_overdue + summary.mine_due_today;
    let read = reach::grants(&mut tx, caller, TASK_READ).await?;
    if !read.is_empty() {
        let scope = people::insights::scope_of(&mut tx, &caller.principal, &read)
            .await?
            .ids();
        let (open, overdue, pool): (i64, i64, i64) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE due_on < $4), \
                    count(*) FILTER (WHERE assignee_membership_id IS NULL) \
             FROM tasks WHERE tenant_id = $1 AND state = ANY($2) \
               AND ($3::uuid[] IS NULL OR subject_employee_id = ANY($3)) \
               AND (record_id IS NULL OR record_id <> ALL($5)) AND (source_ref IS NULL OR source_ref <> ALL($5))",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(OPEN_STATES.as_slice())
        .bind(&scope)
        .bind(day.today)
        .bind(&kept)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("count tasks in reach"))?;
        summary.all_open = Some(open);
        summary.all_overdue = Some(overdue);
        summary.all_pool = Some(pool);
    }
    tx.commit().await?;
    Ok(summary)
}

// --- one task -----------------------------------------------------------------------------------

/// What `relation` lets the caller do with `row` now.
pub(crate) fn actions_of(
    row: &TaskRow,
    relation: &Relation,
    may_close_unproven: bool,
    me: Uuid,
    now: DateTime<Utc>,
) -> TaskActions {
    let open = row.state.is_open();
    TaskActions {
        take: open && row.in_pool() && relation.pool_member,
        start: relation.assignee && matches!(row.state, TaskState::Open | TaskState::Waiting),
        done: relation.assignee && open && row.proof_mode == TaskProofMode::OwnWord,
        wait: relation.assignee && matches!(row.state, TaskState::Open | TaskState::InProgress),
        reopen: (relation.creator || relation.manager) && reopenable(row, now),
        reassign: open
            && (relation.creator
                || relation.manager
                || (relation.assignee && row.reassign_allowed)),
        remind: open
            && (relation.creator || relation.manager)
            && row.assignee_membership_id != Some(me)
            && reminder_allowed(row, now),
        edit: open && relation.creator && !row.automatic(),
        close_unproven: open && row.proof_mode == TaskProofMode::Record && may_close_unproven,
        cancel: open && ((relation.creator && !row.automatic()) || relation.manager),
        stop_repeat: relation.creator && row.series_id.is_some(),
        comment: relation.can_read(),
    }
}

/// A closed task reopens within [`REOPEN_DAYS`] unless its record proved it, its source was
/// cancelled or its window ended (those states belong to the record).
pub(crate) fn reopenable(row: &TaskRow, now: DateTime<Utc>) -> bool {
    use crate::model::TaskClosure as C;
    matches!(
        row.closed_as,
        Some(C::OwnWord | C::Checklist | C::Unproven | C::Manual)
    ) && row
        .closed_at
        .is_some_and(|at| (now - at).num_days() < REOPEN_DAYS)
}

pub(crate) fn reminder_allowed(row: &TaskRow, now: DateTime<Utc>) -> bool {
    row.last_reminded_at
        .is_none_or(|at| (now - at).num_hours() >= REMIND_HOURS)
}

/// One task as the caller may see it: 404 when he may not read it (no hint it exists). The linked
/// record's facts only when the caller may read that record (D3).
pub async fn get(module: &Tasks, caller: &Caller<'_>, id: Uuid) -> Result<Task, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let row = store::load(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let relation = reach::visible(&mut tx, caller, &row).await?;
    let full = relation.can_read();
    let close_grants = reach::grants(&mut tx, caller, TASK_CLOSE_UNPROVEN).await?;
    let may_close =
        reach::covers_subject(&mut tx, caller, &close_grants, row.subject_employee_id).await?;
    let day = company_day(&mut tx, module.clock.now()).await?;
    let items = checklist_items(&mut tx, id).await?;
    let series = match row.series_id {
        Some(series_id) => crate::series::load_view(&mut tx, series_id).await?,
        None => None,
    };
    let previous = if full {
        crate::runs::previous(&mut tx, &row).await?
    } else {
        Vec::new()
    };
    let went_on = crate::runs::went_on(&mut tx, &row).await?;
    let (mut people, roles) = row.refs();
    people.extend(
        previous
            .iter()
            .filter_map(|task| task.closed_by_membership_id),
    );
    people.extend(items.iter().filter_map(|(_, _, _, _, by)| *by));
    let refs = Refs::load(
        &mut tx,
        &people,
        &roles,
        &row.rule_id.into_iter().collect::<Vec<_>>(),
    )
    .await?;
    tx.commit().await?;
    let record_summary = match row.record {
        Some(link) if full => {
            let mut summary = module.records.summary(*caller, link).await;
            // Who does the work must know what it is about (T-0230). Only for a task a rule made: a
            // person who links a request to a task of his own opens nothing with it.
            let does_it = relation.assignee || relation.pool_member;
            if !summary.access
                && does_it
                && row.rule_id.is_some()
                && let Some(request) = row.source_ref
            {
                let tenant = caller.principal.tenant;
                summary.brief = module.records.request_brief(tenant, request).await;
            }
            Some(summary)
        }
        _ => None,
    };
    let checklist: Vec<TaskChecklistItem> = items
        .iter()
        .map(
            |(item_id, position, text, done_at, done_by)| TaskChecklistItem {
                id: *item_id,
                position: *position,
                text: text.clone(),
                done: done_at.is_some(),
                done_at: done_at.map(Timestamp::from_datetime),
                done_by: refs.member(*done_by),
            },
        )
        .collect();
    let done = i32::try_from(checklist.iter().filter(|item| item.done).count()).unwrap_or(i32::MAX);
    let total = i32::try_from(checklist.len()).unwrap_or(i32::MAX);
    let mut actions = actions_of(
        &row,
        &relation,
        may_close && full,
        caller.principal.membership_id,
        day.now,
    );
    actions.reopen = actions.reopen && !went_on;
    let previous_results = previous
        .into_iter()
        .filter_map(|task| {
            Some(TaskResult {
                task_id: task.id,
                number: task.number,
                title: task.title,
                closed_by: refs.member(task.closed_by_membership_id),
                closed_at: task.closed_at.map(Timestamp::from_datetime),
                result_fields: task.result_fields,
                result: task.result?,
            })
        })
        .collect();
    let task = Task {
        id: row.id,
        number: row.number.clone(),
        title: row.title.clone(),
        title_key: row.title_key.clone(),
        details: row.details.clone(),
        state: row.state,
        priority: row.priority,
        source: row.source,
        record: row.record,
        record_summary,
        subject: refs.employee(row.subject_employee_id),
        requester: refs.member(row.requester_membership_id),
        creator: refs.member(row.creator_membership_id),
        rule: refs.rule(row.rule_id),
        template_id: row.template_id,
        series_id: row.series_id,
        assignee: refs.member(row.assignee_membership_id),
        pool_role: refs.role(row.pool_role_id),
        in_pool: row.in_pool(),
        due_on: row.due_on.map(CivilDate::from_naive),
        due_at: row.due_at.map(Timestamp::from_datetime),
        overdue_days: row.overdue_days(day.today),
        due_soon: row.due_soon(day.today),
        proof_mode: row.proof_mode,
        proof_state: row.proof_state.clone(),
        closed_as: row.closed_as,
        closed_at: row.closed_at.map(Timestamp::from_datetime),
        closed_by: refs.member(row.closed_by_membership_id),
        close_reason: row.close_reason.clone(),
        waiting_reason: row.waiting_reason.clone(),
        reassign_allowed: row.reassign_allowed,
        last_reminded_at: row.last_reminded_at.map(Timestamp::from_datetime),
        checklist,
        checklist_total: total,
        checklist_done: done,
        actions,
        created_at: Timestamp::from_datetime(row.created_at),
        updated_at: Timestamp::from_datetime(row.updated_at),
        version: row.version,
        series,
        result_fields: row.result_fields.clone(),
        result: row.result.clone(),
        previous_results,
        result_only: false,
    };
    Ok(if full { task } else { only_result(task) })
}

/// What a receiver who is nothing else to the task sees: what it was, who closed it and, while it is
/// done, its result. Everything else is empty, or the same value for every task where the contract
/// wants one. A new field of [`Task`] must be decided here: the test compares the whole answer.
fn only_result(task: Task) -> Task {
    let done = task.state == TaskState::Done;
    Task {
        details: None,
        priority: TaskPriority::Normal,
        source: TaskSource::Manual,
        record: None,
        record_summary: None,
        subject: None,
        requester: None,
        creator: None,
        rule: None,
        template_id: None,
        series_id: None,
        series: None,
        assignee: None,
        pool_role: None,
        in_pool: false,
        due_on: None,
        due_at: None,
        overdue_days: None,
        due_soon: false,
        proof_mode: TaskProofMode::OwnWord,
        proof_state: None,
        closed_as: None,
        close_reason: None,
        waiting_reason: None,
        reassign_allowed: false,
        last_reminded_at: None,
        checklist: Vec::new(),
        checklist_total: 0,
        checklist_done: 0,
        actions: TaskActions::default(),
        result: task.result.filter(|_| done),
        previous_results: Vec::new(),
        result_only: true,
        ..task
    }
}

/// [`only_result`] for a row of the list.
fn only_result_row(item: TaskListItem) -> TaskListItem {
    TaskListItem {
        priority: TaskPriority::Normal,
        source: TaskSource::Manual,
        record: None,
        subject: None,
        assignee: None,
        pool_role: None,
        in_pool: false,
        due_on: None,
        due_at: None,
        overdue_days: None,
        due_soon: false,
        proof_mode: TaskProofMode::OwnWord,
        proof_state: None,
        closed_as: None,
        waiting_reason: None,
        checklist_total: 0,
        checklist_done: 0,
        series_id: None,
        result_only: true,
        ..item
    }
}

/// (id, position, text, done_at, done_by) of the checklist of `task_id`, in order.
pub(crate) type ItemRow = (Uuid, i32, String, Option<DateTime<Utc>>, Option<Uuid>);

pub(crate) async fn checklist_items(
    tx: &mut TenantTx,
    task_id: Uuid,
) -> Result<Vec<ItemRow>, AppError> {
    sqlx::query_as(
        "SELECT id, position, text, done_at, done_by_membership_id FROM task_checklist_items \
         WHERE tenant_id = $1 AND task_id = $2 ORDER BY position, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(task_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read checklist"))
}

// --- create -------------------------------------------------------------------------------------

/// Checks a checklist: 0–50 items of 1–200 characters (trimmed).
pub(crate) fn clean_checklist(
    items: &[String],
    field: &str,
    problems: &mut Vec<kernel::FieldError>,
) -> Vec<String> {
    if items.len() > CHECKLIST_MAX_ITEMS {
        problems.push(field_error(field, "TOO_MANY"));
    }
    items
        .iter()
        .enumerate()
        .map(|(index, text)| {
            required_text(
                text,
                &format!("{field}[{index}]"),
                1,
                CHECKLIST_TEXT_MAX,
                problems,
            )
        })
        .collect()
}

/// Exactly one of a person / a role pool.
pub(crate) fn one_assignee(
    person: Option<Uuid>,
    pool: Option<Uuid>,
    problems: &mut Vec<kernel::FieldError>,
) {
    match (person, pool) {
        (Some(_), Some(_)) => problems.push(field_error("pool_role_id", "CONFLICT")),
        (None, None) => problems.push(field_error("assignee_membership_id", "REQUIRED")),
        _ => {}
    }
}

/// A manual task (needs `tasks.task.create`; assignment limits D6 on the server). With `repeat` it
/// is the first occurrence of a new series. The assignee (or every pool member) gets TASK_ASSIGNED.
pub async fn create(
    module: &Tasks,
    caller: &Caller<'_>,
    input: &NewTaskInput,
) -> Result<Task, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, TASK_CREATE).await?;
    let day = company_day(&mut tx, module.clock.now()).await?;
    let mut problems = Vec::new();
    let title = required_text(&input.title, "title", TITLE_MIN, TITLE_MAX, &mut problems);
    let details = optional_text(
        input.details.as_deref(),
        "details",
        DETAILS_MAX,
        &mut problems,
    );
    let checklist = clean_checklist(&input.checklist, "checklist", &mut problems);
    one_assignee(
        input.assignee_membership_id,
        input.pool_role_id,
        &mut problems,
    );
    if input.due_on.is_some_and(|due| due.as_naive() < day.today) {
        problems.push(field_error("due_on", "IN_THE_PAST"));
    }
    if input.due_at.is_some_and(|at| at.as_datetime() < day.now) {
        problems.push(field_error("due_at", "IN_THE_PAST"));
    }
    let proof = if input.close_on_record {
        match input
            .record
            .and_then(|link| link.record_type.manual_proof_state())
        {
            Some(state) => (TaskProofMode::Record, Some(state.to_owned())),
            None => {
                problems.push(field_error("record", "NO_TARGET_STATE"));
                (TaskProofMode::OwnWord, None)
            }
        }
    } else if input.checklist_closes {
        if checklist.is_empty() {
            problems.push(field_error("checklist", "REQUIRED"));
        }
        (TaskProofMode::Checklist, None)
    } else {
        (TaskProofMode::OwnWord, None)
    };
    let repeat = match &input.repeat {
        Some(repeat) => {
            if input.due_on.is_none() {
                problems.push(field_error("due_on", "REQUIRED"));
            }
            Some(crate::series::check(repeat, &mut problems))
        }
        None => None,
    };
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    if let Some(person) = input.assignee_membership_id {
        reach::check_assignee(&mut tx, caller, person, "assignee_membership_id").await?;
    }
    if let Some(role) = input.pool_role_id {
        reach::check_pool(&mut tx, caller, role, "pool_role_id").await?;
    }
    if let Some(subject) = input.subject_employee_id {
        reach::check_subject(&mut tx, caller, subject).await?;
    }
    // A task closed by its record gives no answers; any other asks what its template asks.
    let mut result_fields = match input.template_id {
        Some(template) => {
            crate::templates::require_active(&mut tx, template)
                .await?
                .result_fields
        }
        None => Vec::new(),
    };
    if proof.0 == TaskProofMode::Record {
        result_fields.clear();
    }
    // The last tick cannot carry answers: such a task closes by hand, once every item is ticked.
    let proof_mode = if result_fields.is_empty() {
        proof.0
    } else {
        TaskProofMode::OwnWord
    };
    tx.commit().await?;
    // The linked record must be readable by the creator (never link what one cannot see).
    if let Some(link) = input.record {
        let summary = module.records.summary(*caller, link).await;
        if !summary.access {
            return Err(invalid("record", "NOT_FOUND"));
        }
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let series_id = match (&repeat, input.due_on) {
        (Some(rule), Some(due)) => {
            let settings = tenancy::settings::current_settings(&mut tx).await?;
            Some(
                crate::series::insert(
                    &mut tx,
                    caller.principal.membership_id,
                    rule,
                    due.as_naive(),
                    i32::from(settings.tasks_repeat_lead_days),
                )
                .await?,
            )
        }
        _ => None,
    };
    let new = NewTask {
        title,
        details,
        source: Some(TaskSource::Manual),
        record: input.record,
        subject_employee_id: input.subject_employee_id,
        creator_membership_id: Some(caller.principal.membership_id),
        template_id: input.template_id,
        series_id,
        assignee_membership_id: input.assignee_membership_id,
        pool_role_id: input.pool_role_id,
        priority: Some(input.priority.unwrap_or(TaskPriority::Normal)),
        due_on: input.due_on.map(|d| d.as_naive()),
        due_at: input.due_at.map(|at| at.as_datetime()),
        proof_mode: Some(proof_mode),
        proof_state: proof.1,
        checklist,
        result_fields,
        ..NewTask::default()
    };
    let id = store::insert(&mut tx, &new, day.today.year())
        .await?
        .ok_or_else(AppError::internal)?;
    let row = store::load(&mut tx, id)
        .await?
        .ok_or_else(AppError::internal)?;
    let doers = store::doers(&mut tx, &row).await?;
    store::notify(
        &mut tx,
        alerts::NotificationKind::TaskAssigned,
        &row,
        &doers,
        Some(caller.principal.membership_id),
        None,
    )
    .await?;
    crate::daily::ensure_schedule(&mut tx, day.now).await?;
    tx.commit().await?;
    tracing::info!(task_id = %id, "task created");
    get(module, caller, id).await
}

// --- edit ---------------------------------------------------------------------------------------

/// The creator edits an open manual task (all fields replaced); 409 STATE_CHANGED on a stale
/// `version`. A due-date change is its own timeline event.
pub async fn update(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    input: &TaskUpdateInput,
) -> Result<Task, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let row = store::lock(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let (relation, _) = reach::readable(&mut tx, caller, &row).await?;
    if !relation.creator || row.automatic() {
        return Err(crate::forbidden());
    }
    if row.version != input.version || !row.state.is_open() {
        return Err(state_changed());
    }
    let day = company_day(&mut tx, module.clock.now()).await?;
    let mut problems = Vec::new();
    let title = required_text(&input.title, "title", TITLE_MIN, TITLE_MAX, &mut problems);
    let details = optional_text(
        input.details.as_deref(),
        "details",
        DETAILS_MAX,
        &mut problems,
    );
    let due_on = input.due_on.map(|d| d.as_naive());
    if due_on != row.due_on && due_on.is_some_and(|due| due < day.today) {
        problems.push(field_error("due_on", "IN_THE_PAST"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    sqlx::query(
        "UPDATE tasks SET title = $3, details = $4, due_on = $5, due_at = $6, priority = $7, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&title)
    .bind(&details)
    .bind(due_on)
    .bind(input.due_at.map(|at| at.as_datetime()))
    .bind(input.priority.db_value())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("edit task"))?;
    let me = Some(caller.principal.membership_id);
    if due_on != row.due_on {
        store::event(
            &mut tx,
            id,
            TaskEventKind::DueChanged,
            me,
            None,
            row.due_on.map(|d| d.to_string()),
            due_on.map(|d| d.to_string()),
            None,
        )
        .await?;
    }
    store::event(
        &mut tx,
        id,
        TaskEventKind::Edited,
        me,
        None,
        None,
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    get(module, caller, id).await
}

// --- timeline -----------------------------------------------------------------------------------

/// The timeline of a task, oldest first (readers of the task).
pub async fn events(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    page: &PageRequest,
) -> Result<crate::model::TaskEventPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let row = store::load(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    reach::readable(&mut tx, caller, &row).await?;
    let (after_at, after_id) = after.unzip();
    type EventRow = (
        Uuid,
        String,
        Option<Uuid>,
        Option<Uuid>,
        Option<String>,
        Option<String>,
        Option<String>,
        DateTime<Utc>,
    );
    let mut rows: Vec<EventRow> = sqlx::query_as(
        "SELECT id, kind, actor_membership_id, rule_id, from_value, to_value, reason, at FROM task_events \
         WHERE tenant_id = $1 AND task_id = $2 AND ($3::timestamptz IS NULL OR (at, id) > ($3, $4)) \
         ORDER BY at, id LIMIT $5",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list task events"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    // Taken / reassigned / returned to the pool carry membership or role ids: show their names
    // (the people and roles of a task the caller may already read).
    let moves = |kind: &str| matches!(kind, "TAKEN" | "REASSIGNED" | "RETURNED_TO_POOL");
    let parse = |value: &Option<String>| value.as_deref().and_then(|v| Uuid::try_parse(v).ok());
    let mut actors: Vec<Uuid> = rows.iter().filter_map(|row| row.2).collect();
    let mut moved: Vec<Uuid> = Vec::new();
    for row in rows.iter().filter(|row| moves(&row.1)) {
        moved.extend(parse(&row.4));
        moved.extend(parse(&row.5));
    }
    actors.extend(moved.iter().copied());
    let rules: Vec<Uuid> = rows.iter().filter_map(|row| row.3).collect();
    let refs = Refs::load(&mut tx, &actors, &moved, &rules).await?;
    tx.commit().await?;
    let person = |value: Option<Uuid>| {
        value
            .filter(|id| refs.role(Some(*id)).is_none())
            .and_then(|id| refs.member(Some(id)))
    };
    let role = |value: Option<Uuid>| refs.role(value);
    let items = rows
        .iter()
        .filter_map(|(event_id, kind, actor, rule, from, to, reason, at)| {
            let named = moves(kind);
            let (from_id, to_id) = if named {
                (parse(from), parse(to))
            } else {
                (None, None)
            };
            crate::model::TaskEventKind::from_db(kind).map(|kind| crate::model::TaskEvent {
                id: *event_id,
                kind,
                actor: refs.member(*actor),
                rule: refs.rule(*rule),
                from_value: from.clone(),
                to_value: to.clone(),
                reason: reason.clone(),
                at: Timestamp::from_datetime(*at),
                from_person: person(from_id),
                to_person: person(to_id),
                from_role: role(from_id),
                to_role: role(to_id),
            })
        })
        .collect();
    let page = match (more, rows.last()) {
        (true, Some(last)) => {
            PageInfo::more(format!("{}_{}", last.7.timestamp_micros(), last.0.simple()))
                .map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    Ok(crate::model::TaskEventPage { items, page })
}

// --- whom I may assign to -------------------------------------------------------------------------

/// The people (and pools) the caller may give a task to, by name (D6, the new-task and reassign
/// pickers, @mention candidates): himself, his direct manager, his own team, and — with
/// `tasks.task.create_any` — every active employee with a user that grant covers; roles only when he
/// may use pools (`create_any` or `manage`). `q` narrows by name or code; at most 50 people.
pub async fn assignees(
    module: &Tasks,
    caller: &Caller<'_>,
    q: Option<&str>,
) -> Result<crate::model::TaskAssigneeOptions, AppError> {
    let q = q.map(str::trim).filter(|q| !q.is_empty());
    if q.is_some_and(|q| q.chars().count() > Q_MAX) {
        return Err(invalid("q", "TOO_LONG"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let me = caller.principal.membership_id;
    let (team, manager) = reach::team_and_manager(&mut tx, caller).await?;
    let mut memberships: Vec<Uuid> = vec![me];
    memberships.extend(manager);
    memberships.extend(
        people::directory::memberships_of(&mut tx, &team)
            .await?
            .into_values(),
    );
    let any = reach::grants(&mut tx, caller, crate::TASK_CREATE_ANY).await?;
    if !any.is_empty() {
        match people::insights::scope_of(&mut tx, &caller.principal, &any)
            .await?
            .ids()
        {
            None => memberships.extend(
                people::directory::active_employees(&mut tx)
                    .await?
                    .into_iter()
                    .filter_map(|employee| employee.membership_id),
            ),
            Some(ids) => {
                memberships.extend(
                    people::directory::memberships_of(&mut tx, &ids)
                        .await?
                        .into_values(),
                );
            }
        }
    }
    memberships.sort_unstable();
    memberships.dedup();
    let mut active = Vec::with_capacity(memberships.len());
    for membership in memberships {
        if access::pools::is_active_member(&mut tx, membership).await? {
            active.push(membership);
        }
    }
    let manage = reach::grants(&mut tx, caller, crate::TASK_MANAGE).await?;
    let roles = if any.is_empty() && manage.is_empty() {
        Vec::new()
    } else {
        access::pools::all(&mut tx).await?
    };
    let refs = Refs::load(&mut tx, &active, &[], &[]).await?;
    tx.commit().await?;
    let needle = q.map(str::to_lowercase);
    let matches = |member: &crate::model::TaskMember| {
        let Some(needle) = &needle else {
            return true;
        };
        member.employee.as_ref().is_some_and(|employee| {
            [
                &employee.full_name_ar,
                &employee.full_name_en,
                &employee.employee_code,
            ]
            .iter()
            .any(|text| text.to_lowercase().contains(needle.as_str()))
        })
    };
    let mut people: Vec<crate::model::TaskMember> = active
        .into_iter()
        .filter_map(|id| refs.member(Some(id)))
        .filter(|member| member.membership_id == me || member.employee.is_some())
        .filter(matches)
        .collect();
    // Myself first, then by name.
    people.sort_by(|a, b| {
        (a.membership_id != me)
            .cmp(&(b.membership_id != me))
            .then_with(|| {
                let name = |m: &crate::model::TaskMember| {
                    m.employee.as_ref().map(|e| e.full_name_ar.clone())
                };
                name(a).cmp(&name(b))
            })
    });
    people.truncate(ASSIGNEES_MAX);
    let roles = roles
        .into_iter()
        .filter(|role| {
            needle.as_ref().is_none_or(|needle| {
                role.name_ar.to_lowercase().contains(needle.as_str())
                    || role.name_en.to_lowercase().contains(needle.as_str())
            })
        })
        .map(|role| crate::model::TaskRoleRef {
            id: role.id,
            code: role.code,
            name_ar: role.name_ar,
            name_en: role.name_en,
        })
        .collect();
    Ok(crate::model::TaskAssigneeOptions { people, roles })
}
