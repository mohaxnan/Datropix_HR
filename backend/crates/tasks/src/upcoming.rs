//! What a waiting request will open once it is approved, and for whom (T-0236): the tasks of its type and
//! of its approval path, chosen and worded by the same code that opens them ([`crate::engine`]), on the
//! facts as they are now. A forecast: what is changed before the approval counts.

use access::Caller;
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use approvals::condition::Facts;
use approvals::requests::{RequestReader, RequestStatus};

use crate::chain_tasks::{self, CHAIN_EVENT};
use crate::doers::{DoerIds, Doers, TaskDoer};
use crate::engine::{self, Context, Verdict};
use crate::model::{TaskAssigneeKind, TaskRuleLine};
use crate::{RULE_MANAGE, Tasks};

/// Why a task will open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UpcomingTaskOrigin {
    /// A rule of the request type.
    Type,
    /// The approval path of this request.
    Chain,
}

/// One task that will come.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UpcomingTask {
    pub title_ar: String,
    pub title_en: String,
    /// The translated title of a ready rule, as on a task; show it instead when it is set.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub title_key: Option<String>,
    pub origin: UpcomingTaskOrigin,
    pub doer: TaskDoer,
    /// Due so many days after it opens.
    pub due_days: i32,
    /// It opens when an earlier task of this list is done, not with the approval.
    pub after_another: bool,
    /// Whether it opens depends on the answer of that task.
    pub conditional: bool,
}

/// The tasks that come after the approval of one request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UpcomingTasks {
    /// The request waits for approval. `false` = it does not (any more): `items` is empty.
    pub waiting: bool,
    /// The list is not whole for this reader: all of it is left out for the person the request is about when
    /// somebody else sent it; the tasks that depend on facts for a reader from whom a fact is withheld.
    pub withheld: bool,
    pub items: Vec<UpcomingTask>,
}

/// A line that will open, before its names are read.
struct Coming {
    title_ar: String,
    title_en: String,
    title_key: Option<String>,
    origin: UpcomingTaskOrigin,
    doer: DoerIds,
    due_days: i32,
    after_another: bool,
    conditional: bool,
}

/// The tasks that come after request `request_id`, as `reader` may know them
/// (`approvals::requests::reader_of`, which has checked that he may open the request). That a named person
/// gets no task himself is told only with `tasks.rule.manage`: others read which role gets it (q1168-3).
pub async fn of_request(
    module: &Tasks,
    caller: &Caller<'_>,
    request_id: Uuid,
    reader: RequestReader,
) -> Result<UpcomingTasks, AppError> {
    let waiting = reader.status == RequestStatus::InApproval;
    if !waiting || !reader.sees_answers {
        return Ok(UpcomingTasks {
            waiting,
            withheld: waiting,
            items: Vec::new(),
        });
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let manages = !caller
        .access
        .grants(&mut tx, &caller.principal, RULE_MANAGE)
        .await?
        .is_empty();
    let facts = approvals::requests::follow_up_facts(&mut tx, request_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let context = Context::of(&mut tx, &facts, module.clock.now()).await?;
    let mut coming = Vec::new();
    let mut withheld = false;
    for (def, rule) in
        engine::rules_of_request(&mut tx, facts.module.as_deref(), facts.chain_id).await?
    {
        // A limit is not told by what is listed and what is not: with facts hidden, whatever asks for one is
        // left out whether it holds or not (q1168-2).
        let asks_amount = rule
            .condition
            .as_ref()
            .is_some_and(|condition| condition.min_amount.is_some());
        match context.verdict(&rule) {
            Verdict::OtherType => continue,
            _ if reader.facts_hidden && asks_amount => {
                withheld = true;
                continue;
            }
            Verdict::Not(_) => continue,
            Verdict::Matches => {}
        }
        let record = engine::record_of_request(def, request_id, facts.entity_ref);
        // A task that its record proves does not open without one.
        if def.proof_state.is_some() && record.is_none() {
            continue;
        }
        let english = english_titles(&mut tx, rule.id, &rule.event_code).await?;
        let plan = engine::plan_of(&mut tx, &rule, def, record).await?;
        withheld |= reader.facts_hidden && plan.lines.iter().any(|line| line.condition.is_some());
        let mut kept = Vec::new();
        for (index, line) in plan.lines.iter().enumerate() {
            if engine::kept_from_subject(&mut tx, &context, line).await? {
                kept.push(index);
            }
        }
        for (index, (after_another, conditional)) in
            opening(&plan.lines, &context, reader.facts_hidden, &kept)
        {
            let line = &plan.lines[index];
            let pattern = line.title.as_deref().unwrap_or(def.code);
            let fill = |pattern: &str| {
                crate::templates::render(pattern, context.subject_name.as_deref(), None, None)
            };
            coming.push(Coming {
                title_ar: fill(pattern),
                title_en: fill(english.get(index).map_or(pattern, String::as_str)),
                title_key: (plan.seeded && line.template_id.is_none())
                    .then(|| def.title_key.to_owned()),
                origin: if rule.event_code == CHAIN_EVENT {
                    UpcomingTaskOrigin::Chain
                } else {
                    UpcomingTaskOrigin::Type
                },
                doer: doer_of(line, &context),
                due_days: line.due.days.max(0),
                after_another,
                conditional,
            });
        }
    }
    let ids: Vec<DoerIds> = coming.iter().map(|one| one.doer).collect();
    let names = Doers::load(&mut tx, &ids, context.today).await?;
    tx.commit().await?;
    Ok(UpcomingTasks {
        waiting,
        withheld,
        items: coming
            .into_iter()
            .map(|one| UpcomingTask {
                title_ar: one.title_ar,
                title_en: one.title_en,
                title_key: one.title_key,
                origin: one.origin,
                doer: told(names.name(one.doer), manages),
                due_days: one.due_days,
                after_another: one.after_another,
                conditional: one.conditional,
            })
            .collect(),
    })
}

/// `doer` for a reader who does not manage the rules: when somebody else gets the task, only which role.
fn told(doer: TaskDoer, manages: bool) -> TaskDoer {
    if manages || !doer.missing {
        return doer;
    }
    TaskDoer {
        person: None,
        ..doer
    }
}

/// The English names of the tasks of a path, one per line of its rule; empty for any other rule, whose
/// lines have one title.
async fn english_titles(
    tx: &mut TenantTx,
    rule_id: Uuid,
    event_code: &str,
) -> Result<Vec<String>, AppError> {
    if event_code != CHAIN_EVENT {
        return Ok(Vec::new());
    }
    Ok(chain_tasks::active_tasks(tx, rule_id)
        .await?
        .into_iter()
        .map(|task| task.name_en)
        .collect())
}

/// The lines that will or may open, by index, each with: does it wait for a line before it, and does it
/// depend on that line's answer. A line whose condition does not hold on the request is left out, with all
/// that come after it; with `facts_hidden` so is every line that has a condition, and so are the lines `kept`
/// from the person the request is about (T-0299).
fn opening(
    lines: &[TaskRuleLine],
    context: &Context,
    facts_hidden: bool,
    kept: &[usize],
) -> Vec<(usize, (bool, bool))> {
    let mut found: Vec<(usize, (bool, bool))> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if engine::needs_exit_facts(line)
            || (facts_hidden && line.condition.is_some())
            || kept.contains(&index)
        {
            continue;
        }
        let how = match line.after {
            None if context.holds(line, &Facts::new()) => (false, false),
            None => continue,
            Some(after) => {
                let comes = found
                    .iter()
                    .any(|(above, _)| i32::try_from(*above).is_ok_and(|above| above == after.line));
                if !comes {
                    continue;
                }
                (true, line.condition.is_some())
            }
        };
        found.push((index, how));
    }
    found
}

fn doer_of(line: &TaskRuleLine, context: &Context) -> DoerIds {
    let spec = &line.assignee;
    DoerIds {
        kind: spec.kind,
        // Who approved a step so far is not who approves last.
        person: if spec.kind == TaskAssigneeKind::LastApprover {
            None
        } else {
            context.person(spec)
        },
        role: spec.role_id.filter(|_| spec.kind == TaskAssigneeKind::Role),
    }
}
