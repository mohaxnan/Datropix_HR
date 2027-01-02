//! What a waiting request will open once it is approved, and for whom (T-0236): the tasks of its type and
//! of its approval path, chosen and worded by the same code that opens them ([`crate::engine`]), on the
//! facts as they are now. A forecast: what is changed before the approval counts.

use db::TenantTx;
use kernel::{AppError, TenantContext};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use approvals::condition::Facts;

use crate::Tasks;
use crate::chain_tasks::{self, CHAIN_EVENT};
use crate::doers::{DoerIds, Doers, TaskDoer};
use crate::engine::{self, Context, Verdict};
use crate::model::{TaskAssigneeKind, TaskRuleLine};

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
    pub items: Vec<UpcomingTask>,
}

impl UpcomingTasks {
    /// A request that does not wait for approval.
    pub fn none() -> Self {
        UpcomingTasks {
            waiting: false,
            items: Vec::new(),
        }
    }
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

/// The tasks of waiting request `request_id`. No permission check: the caller has made sure that the
/// reader may open the request and that it waits (`approvals::requests::status_for_reader`).
pub async fn of_request(
    module: &Tasks,
    tenant: &TenantContext,
    request_id: Uuid,
) -> Result<UpcomingTasks, AppError> {
    let mut tx = module.database.begin_tenant(tenant).await?;
    let facts = approvals::requests::follow_up_facts(&mut tx, request_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let context = Context::of(&mut tx, &facts, module.clock.now()).await?;
    let mut coming = Vec::new();
    for (def, rule) in
        engine::rules_of_request(&mut tx, facts.module.as_deref(), facts.chain_id).await?
    {
        if !matches!(context.verdict(&rule), Verdict::Matches) {
            continue;
        }
        let record = engine::record_of_request(def, request_id, facts.entity_ref);
        // A task that its record proves does not open without one.
        if def.proof_state.is_some() && record.is_none() {
            continue;
        }
        let english = english_titles(&mut tx, rule.id, &rule.event_code).await?;
        let plan = engine::plan_of(&mut tx, &rule, def, record).await?;
        for (index, (after_another, conditional)) in opening(&plan.lines, &context) {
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
        waiting: true,
        items: coming
            .into_iter()
            .map(|one| UpcomingTask {
                title_ar: one.title_ar,
                title_en: one.title_en,
                title_key: one.title_key,
                origin: one.origin,
                doer: names.name(one.doer),
                due_days: one.due_days,
                after_another: one.after_another,
                conditional: one.conditional,
            })
            .collect(),
    })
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
/// that come after it.
fn opening(lines: &[TaskRuleLine], context: &Context) -> Vec<(usize, (bool, bool))> {
    let mut found: Vec<(usize, (bool, bool))> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if engine::needs_exit_facts(line) {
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
