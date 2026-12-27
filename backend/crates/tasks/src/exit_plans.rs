//! Exit plans (card T-0258 slice 1, migration 0113): the company keeps several plans of exit tasks, each
//! for the people it applies to, and one leaver gets one of them.
//!
//! A plan is a task rule on [`EXIT_EVENT`] (its name, ordered lines and escalation: validated, run, logged
//! and frozen per run by the same code as every rule, [`crate::rules`] and [`crate::engine`]) plus one
//! `exit_plans` row with what only a plan has:
//! - **who it applies to**: the shared [`Audience`] of the approvals module (legal entities, org units,
//!   roles, employee groups, named people in and out); empty = everyone;
//! - **its state**: DRAFT → PUBLISHED → back to DRAFT, or ARCHIVED (never deleted: runs and tasks name its
//!   rule). Only a PUBLISHED plan is used;
//! - **the default**: at most one PUBLISHED plan, used when no published plan fits the leaver.
//!
//! Which plan a leaver gets ([`choose`], one rule for the engine and for the preview): the most specific
//! published plan that fits him — a plan that names him, then a plan whose rules admit him, then a plan for
//! everyone — else the default. Among equals the default wins, then the oldest plan. No plan = no tasks.
//!
//! A plan edit changes the cases confirmed after it: an open case runs on the copy of the lines its run
//! took (`task_rule_runs.plan`).
//!
//! Every service opens the caller's tenant transaction and checks `tasks.rule.manage` FIRST (company-wide).
//! Not in this slice: a change of one case (ad-hoc task, removed or reassigned task, "no plan"), run order,
//! start triggers, assignee by org role (S2), lines by termination reason or contract type and the
//! receivers of a task's result (they need the facts of the exit case in the event).

use access::Caller;
use approvals::audience::Audience;
use approvals::org::{AudienceCandidate, GroupMembers, OrgDirectory};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode, FieldError, Timestamp};
use people::directory::PeopleDirectory;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::model::{TaskAssigneeKind, TaskAssigneeSpec, TaskRuleInput, TaskRuleLine};
use crate::rules::{self, RuleRow};
use crate::tasks::company_day;
use crate::{RULE_MANAGE, STATE_CHANGED, Tasks, conflict, field_error, invalid, query_failed};

/// The catalog event of an exit plan: an exit case was confirmed.
pub const EXIT_EVENT: &str = "EOS_CASE_OPENED";

pub const PLAN_CREATED: Action = Action::new("tasks.exit_plan.create");
pub const PLAN_UPDATED: Action = Action::new("tasks.exit_plan.update");
pub const PLAN_STATUS_SET: Action = Action::new("tasks.exit_plan.set_status");
pub const PLAN_DEFAULT_SET: Action = Action::new("tasks.exit_plan.set_default");

/// A plan name, as the rule stores it.
const NAME_MAX: usize = 200;

// --- shapes -------------------------------------------------------------------------------------

/// DRAFT (being written, not used), PUBLISHED (used for the exits confirmed from now on), ARCHIVED (kept
/// for the cases that ran on it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitPlanStatus {
    Draft,
    Published,
    Archived,
}

impl ExitPlanStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            ExitPlanStatus::Draft => "DRAFT",
            ExitPlanStatus::Published => "PUBLISHED",
            ExitPlanStatus::Archived => "ARCHIVED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "DRAFT" => Some(ExitPlanStatus::Draft),
            "PUBLISHED" => Some(ExitPlanStatus::Published),
            "ARCHIVED" => Some(ExitPlanStatus::Archived),
            _ => None,
        }
    }
}

/// One exit plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitPlan {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    /// Who the plan applies to; all empty = everyone.
    pub audience: Audience,
    /// The tasks, in the order the company set.
    pub lines: Vec<TaskRuleLine>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub escalation_role_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub escalation_days: Option<i32>,
    pub reassign_allowed: bool,
    pub status: ExitPlanStatus,
    /// Used when no published plan fits the leaver.
    pub is_default: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub published_at: Option<Timestamp>,
    pub updated_at: Timestamp,
    pub version: i32,
}

/// A new plan (always DRAFT) or the new content of one (`version` required then).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExitPlanInput {
    pub name_ar: String,
    pub name_en: String,
    #[serde(default)]
    pub audience: Audience,
    pub lines: Vec<TaskRuleLine>,
    #[serde(default)]
    pub escalation_role_id: Option<Uuid>,
    #[serde(default)]
    pub escalation_days: Option<i32>,
    #[serde(default)]
    pub reassign_allowed: Option<bool>,
    #[serde(default)]
    pub version: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitPlanList {
    /// The default first, then PUBLISHED, DRAFT, ARCHIVED; by name inside each.
    pub items: Vec<ExitPlan>,
}

/// Publish, take back to DRAFT, archive or restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExitPlanStatusInput {
    pub status: ExitPlanStatus,
    pub version: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExitPlanDefaultInput {
    pub is_default: bool,
    pub version: i32,
}

/// Why a plan is the one a leaver gets, most specific first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitPlanMatchedBy {
    /// The plan names him.
    Named,
    /// The rules of the plan (entity, unit, role, group, months of service) admit him.
    Audience,
    /// The plan is for everyone.
    Everyone,
    /// No published plan fits him: the company's default.
    Default,
}

impl ExitPlanMatchedBy {
    const fn rank(self) -> u8 {
        match self {
            ExitPlanMatchedBy::Named => 3,
            ExitPlanMatchedBy::Audience => 2,
            ExitPlanMatchedBy::Everyone => 1,
            ExitPlanMatchedBy::Default => 0,
        }
    }
}

/// The plan an exit of one employee would get today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitPlanMatch {
    /// `null` = no published plan fits and there is no default: his exit opens no tasks.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub plan: Option<ExitPlan>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub matched_by: Option<ExitPlanMatchedBy>,
    /// The other published plans that fit him too and were not chosen.
    pub other_matches: i32,
}

// --- rows ---------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct PlanRow {
    id: Uuid,
    rule_id: Uuid,
    audience: Audience,
    status: ExitPlanStatus,
    is_default: bool,
    published_at: Option<DateTime<Utc>>,
    version: i32,
    updated_at: DateTime<Utc>,
    name_ar: String,
    name_en: String,
    lines: Vec<TaskRuleLine>,
    escalation_role_id: Option<Uuid>,
    escalation_days: Option<i32>,
    reassign_allowed: bool,
}

macro_rules! plan_select {
    () => {
        "SELECT p.id, p.rule_id, p.audience, p.status, p.is_default, p.published_at, p.version, p.updated_at, \
                r.name_ar, r.name_en, r.lines, r.escalation_role_id, r.escalation_days, r.reassign_allowed \
         FROM exit_plans p JOIN task_rules r ON r.tenant_id = p.tenant_id AND r.id = p.rule_id \
         WHERE p.tenant_id = $1"
    };
}

fn to_plan(row: &PgRow) -> Result<PlanRow, sqlx::Error> {
    let audience: serde_json::Value = row.try_get("audience")?;
    let lines: serde_json::Value = row.try_get("lines")?;
    let status: String = row.try_get("status")?;
    Ok(PlanRow {
        id: row.try_get("id")?,
        rule_id: row.try_get("rule_id")?,
        audience: serde_json::from_value(audience)
            .map_err(|_| sqlx::Error::Decode("exit plan audience".into()))?,
        status: ExitPlanStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("exit plan status".into()))?,
        is_default: row.try_get("is_default")?,
        published_at: row.try_get("published_at")?,
        version: row.try_get("version")?,
        updated_at: row.try_get("updated_at")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        lines: serde_json::from_value(lines)
            .map_err(|_| sqlx::Error::Decode("exit plan lines".into()))?,
        escalation_role_id: row.try_get("escalation_role_id")?,
        escalation_days: row.try_get("escalation_days")?,
        reassign_allowed: row.try_get("reassign_allowed")?,
    })
}

fn view(row: PlanRow) -> ExitPlan {
    ExitPlan {
        id: row.id,
        name_ar: row.name_ar,
        name_en: row.name_en,
        audience: row.audience,
        lines: row.lines,
        escalation_role_id: row.escalation_role_id,
        escalation_days: row.escalation_days,
        reassign_allowed: row.reassign_allowed,
        status: row.status,
        is_default: row.is_default,
        published_at: row.published_at.map(Timestamp::from_datetime),
        updated_at: Timestamp::from_datetime(row.updated_at),
        version: row.version,
    }
}

async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<PlanRow>, AppError> {
    let row = sqlx::query(concat!(plan_select!(), " AND p.id = $2"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("load exit plan"))?;
    row.as_ref()
        .map(to_plan)
        .transpose()
        .map_err(query_failed("decode exit plan"))
}

/// The plans in use, the oldest first (the order that breaks a tie).
async fn published(tx: &mut TenantTx) -> Result<Vec<PlanRow>, AppError> {
    let rows = sqlx::query(concat!(
        plan_select!(),
        " AND p.status = 'PUBLISHED' ORDER BY p.created_at, p.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read published exit plans"))?;
    rows.iter()
        .map(to_plan)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode exit plan"))
}

// --- which plan ---------------------------------------------------------------------------------

/// What the audiences are evaluated on for one employee.
struct Leaver<'a> {
    employee: Uuid,
    candidate: Option<&'a AudienceCandidate>,
    roles: &'a [String],
    groups: &'a GroupMembers,
    today: NaiveDate,
}

/// Does `audience` (of a plan that is the default or not) give this leaver the plan, and why. A person
/// the default plan leaves out by name does not get it as the default either.
fn fit(audience: &Audience, is_default: bool, leaver: &Leaver<'_>) -> Option<ExitPlanMatchedBy> {
    let no_rules = audience.legal_entity_ids.is_empty()
        && audience.org_unit_ids.is_empty()
        && audience.min_service_months.is_none()
        && audience.role_codes.is_empty()
        && audience.group_ids.is_empty();
    let named = audience.include.contains(&leaver.employee);
    // A plan that only names people is for them alone, not for everyone plus them.
    let only_named = no_rules && !audience.include.is_empty();
    let admitted = (named || !only_named)
        && audience.admits(
            leaver.employee,
            leaver.candidate,
            leaver.roles,
            leaver.groups,
            leaver.today,
        );
    if admitted {
        Some(if named {
            ExitPlanMatchedBy::Named
        } else if no_rules {
            ExitPlanMatchedBy::Everyone
        } else {
            ExitPlanMatchedBy::Audience
        })
    } else if is_default && !audience.exclude.contains(&leaver.employee) {
        Some(ExitPlanMatchedBy::Default)
    } else {
        None
    }
}

/// The index of the plan to use among `fits` (one entry per plan, the oldest plan first: why it fits and
/// whether it is the default): the most specific; among equals the default, then the oldest.
fn best(fits: &[(Option<ExitPlanMatchedBy>, bool)]) -> Option<usize> {
    let mut chosen: Option<(usize, (u8, bool))> = None;
    for (index, (by, is_default)) in fits.iter().enumerate() {
        let Some(by) = by else {
            continue;
        };
        let key = (by.rank(), *is_default);
        if chosen.is_none_or(|(_, held)| key > held) {
            chosen = Some((index, key));
        }
    }
    chosen.map(|(index, _)| index)
}

/// The plan an exit of `employee` gets on `today`, why, and how many other published plans fit him.
/// No permission check: the engine and [`matching`] call it.
async fn choose(
    tx: &mut TenantTx,
    employee: Uuid,
    today: NaiveDate,
) -> Result<Option<(PlanRow, ExitPlanMatchedBy, i32)>, AppError> {
    let mut plans = published(tx).await?;
    if plans.is_empty() {
        return Ok(None);
    }
    let org = PeopleDirectory;
    let candidates = org.audience_candidates(tx, Some(employee)).await?;
    let candidate = candidates.iter().find(|one| one.subject_ref == employee);
    let roles: Vec<String> = match candidate.and_then(|one| one.membership_id) {
        Some(membership) => {
            let ids = access::pools::roles_of(tx, membership).await?;
            access::pools::names(tx, &ids)
                .await?
                .into_values()
                .map(|role| role.code)
                .collect()
        }
        None => Vec::new(),
    };
    let group_ids = groups_of(&plans);
    let groups = if group_ids.is_empty() {
        GroupMembers::new()
    } else {
        org.group_members(tx, &group_ids, Some(employee), today)
            .await?
    };
    let leaver = Leaver {
        employee,
        candidate,
        roles: &roles,
        groups: &groups,
        today,
    };
    let fits: Vec<(Option<ExitPlanMatchedBy>, bool)> = plans
        .iter()
        .map(|plan| {
            (
                fit(&plan.audience, plan.is_default, &leaver),
                plan.is_default,
            )
        })
        .collect();
    let Some(index) = best(&fits) else {
        return Ok(None);
    };
    let Some((Some(by), _)) = fits.get(index).copied() else {
        return Ok(None);
    };
    let others = fits.iter().filter(|(by, _)| by.is_some()).count() - 1;
    let plan = plans.swap_remove(index);
    Ok(Some((plan, by, i32::try_from(others).unwrap_or(i32::MAX))))
}

/// Every group the audiences of `plans` name, once.
fn groups_of(plans: &[PlanRow]) -> Vec<Uuid> {
    let mut groups: Vec<Uuid> = plans
        .iter()
        .flat_map(|plan| plan.audience.group_ids.iter().copied())
        .collect();
    groups.sort_unstable();
    groups.dedup();
    groups
}

/// The rule of the plan that the exit of `employee` runs on `today`; `None` = no plan (no tasks). The
/// engine calls it when the exit case is confirmed.
pub(crate) async fn rule_of_leaver(
    tx: &mut TenantTx,
    employee: Uuid,
    today: NaiveDate,
) -> Result<Option<RuleRow>, AppError> {
    let Some((plan, by, _)) = choose(tx, employee, today).await? else {
        return Ok(None);
    };
    tracing::info!(plan_id = %plan.id, matched_by = ?by, "exit plan chosen");
    rules::load(tx, plan.rule_id).await
}

/// The plan an exit of `employee_id` would get today (`tasks.rule.manage`). 404 unknown employee (another
/// company's included); 403 when a published plan names a group the caller may not read the members of.
pub async fn matching(
    module: &Tasks,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<ExitPlanMatch, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    if people::directory::employee_facts(&mut tx, employee_id)
        .await?
        .is_none()
    {
        return Err(AppError::not_found());
    }
    // The answer tells whether he is in a group: asked only of who may read every group in play.
    let group_ids = groups_of(&published(&mut tx).await?);
    if !group_ids.is_empty() {
        PeopleDirectory
            .require_group_reader(&mut tx, caller, &group_ids)
            .await?;
    }
    let today = company_day(&mut tx, module.clock.now()).await?.today;
    let chosen = choose(&mut tx, employee_id, today).await?;
    tx.commit().await?;
    Ok(match chosen {
        Some((plan, by, others)) => ExitPlanMatch {
            plan: Some(view(plan)),
            matched_by: Some(by),
            other_matches: others,
        },
        None => ExitPlanMatch {
            plan: None,
            matched_by: None,
            other_matches: 0,
        },
    })
}

// --- reading ------------------------------------------------------------------------------------

/// Every plan of the company (`tasks.rule.manage`), archived ones included.
pub async fn list(module: &Tasks, caller: &Caller<'_>) -> Result<ExitPlanList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let rows = sqlx::query(concat!(
        plan_select!(),
        " ORDER BY p.is_default DESC, \
           CASE p.status WHEN 'PUBLISHED' THEN 0 WHEN 'DRAFT' THEN 1 ELSE 2 END, r.name_ar, p.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list exit plans"))?;
    let plans = rows
        .iter()
        .map(to_plan)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode exit plan"))?;
    tx.commit().await?;
    Ok(ExitPlanList {
        items: plans.into_iter().map(view).collect(),
    })
}

/// One plan (`tasks.rule.manage`). 404 unknown (another company's id included).
pub async fn get(module: &Tasks, caller: &Caller<'_>, id: Uuid) -> Result<ExitPlan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let plan = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(view(plan))
}

// --- checks -------------------------------------------------------------------------------------

/// The assignee kinds that need a request: an exit has no requester and no approver.
fn needs_request(spec: &TaskAssigneeSpec) -> bool {
    matches!(
        spec.kind,
        TaskAssigneeKind::LastApprover | TaskAssigneeKind::Requester
    )
}

/// What a plan line may not carry today, every problem at once. A condition and a line for some
/// termination reasons or contract types need facts of the exit case that the event does not bring
/// yet, and the receivers of a result are told on the facts of a request: all refused, so nothing a
/// plan says is silently skipped at every exit.
fn line_problems(lines: &[TaskRuleLine]) -> Vec<FieldError> {
    let mut problems = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let field = format!("lines[{index}]");
        if line.condition.is_some() {
            problems.push(field_error(format!("{field}.condition"), "NOT_ALLOWED"));
        }
        if !line.termination_reasons.is_empty() {
            problems.push(field_error(
                format!("{field}.termination_reasons"),
                "NOT_ALLOWED",
            ));
        }
        if !line.contract_types.is_empty() {
            problems.push(field_error(
                format!("{field}.contract_types"),
                "NOT_ALLOWED",
            ));
        }
        if needs_request(&line.assignee) {
            problems.push(field_error(format!("{field}.assignee.kind"), "NOT_ALLOWED"));
        }
        if !line.result_to.is_empty() {
            problems.push(field_error(format!("{field}.result_to"), "NOT_ALLOWED"));
        }
    }
    problems
}

/// The content of a plan as a rule input on [`EXIT_EVENT`].
fn rule_input(
    name_ar: &str,
    name_en: &str,
    lines: &[TaskRuleLine],
    escalation_role_id: Option<Uuid>,
    escalation_days: Option<i32>,
) -> TaskRuleInput {
    TaskRuleInput {
        event_code: EXIT_EVENT.to_owned(),
        name_ar: name_ar.to_owned(),
        name_en: name_en.to_owned(),
        condition: None,
        lines: lines.to_vec(),
        escalation_role_id,
        escalation_days,
        reassign_allowed: None,
        enabled: None,
        version: None,
    }
}

/// Checks the content of a plan as the rules check a rule, plus what only a plan refuses; every problem
/// at once.
async fn clean_content(
    tx: &mut TenantTx,
    input: &TaskRuleInput,
    mut problems: Vec<FieldError>,
) -> Result<rules::Clean, AppError> {
    problems.extend(line_problems(&input.lines));
    match rules::clean(tx, input).await {
        Ok(clean) if problems.is_empty() => Ok(clean),
        Ok(_) => Err(AppError::validation(problems)),
        Err(error) if error.code == ErrorCode::ValidationFailed => {
            problems.extend(error.details);
            Err(AppError::validation(problems))
        }
        Err(error) => Err(error),
    }
}

/// The problems of an audience being saved, on `audience.<field>`: its shape, every role and every group
/// exists (the groups stay locked until the commit, so none is deleted while it is put to use).
async fn audience_problems(
    tx: &mut TenantTx,
    audience: &Audience,
) -> Result<Vec<FieldError>, AppError> {
    let mut problems: Vec<FieldError> = match audience.validate() {
        Ok(()) => Vec::new(),
        Err(error) => error
            .details
            .into_iter()
            .map(|detail| field_error(format!("audience.{}", detail.field), &detail.code))
            .collect(),
    };
    for (index, code) in audience.role_codes.iter().enumerate() {
        if access::roles::find_role(tx, code).await?.is_none() {
            problems.push(field_error(
                format!("audience.role_codes[{index}]"),
                "NOT_FOUND",
            ));
        }
    }
    let found = people::groups::lock_shared(tx, &audience.group_ids).await?;
    for (index, group) in audience.group_ids.iter().enumerate() {
        if !found.contains(group) {
            problems.push(field_error(
                format!("audience.group_ids[{index}]"),
                "NOT_FOUND",
            ));
        }
    }
    Ok(problems)
}

/// The checked content and audience of `input`; 403 when the audience names a group the caller may not
/// read the members of (a group on a personal field needs the personal-data right).
async fn checked(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    input: &ExitPlanInput,
) -> Result<rules::Clean, AppError> {
    let problems = audience_problems(tx, &input.audience).await?;
    let content = rule_input(
        &input.name_ar,
        &input.name_en,
        &input.lines,
        input.escalation_role_id,
        input.escalation_days,
    );
    let clean = clean_content(tx, &content, problems).await?;
    if !input.audience.group_ids.is_empty() {
        PeopleDirectory
            .require_group_reader(tx, caller, &input.audience.group_ids)
            .await?;
    }
    Ok(clean)
}

fn changed() -> AppError {
    conflict(
        "The exit plan changed in the meantime; reload it.",
        "version",
        STATE_CHANGED,
    )
}

// --- writing ------------------------------------------------------------------------------------

/// The rule row of a new plan: off until the plan is published.
async fn insert_rule(
    tx: &mut TenantTx,
    name_ar: &str,
    name_en: &str,
    lines: &[TaskRuleLine],
    escalation: (Option<Uuid>, Option<i32>),
    reassign_allowed: bool,
    created_by: Uuid,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, escalation_role_id, \
           escalation_days, reassign_allowed, enabled, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, false, $9) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(EXIT_EVENT)
    .bind(name_ar)
    .bind(name_en)
    .bind(json!(lines))
    .bind(escalation.0)
    .bind(escalation.1)
    .bind(reassign_allowed)
    .bind(created_by)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert exit plan rule"))
}

async fn insert_plan(
    tx: &mut TenantTx,
    rule_id: Uuid,
    audience: &Audience,
    created_by: Uuid,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO exit_plans (tenant_id, rule_id, audience, created_by_membership_id) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(rule_id)
    .bind(json!(audience))
    .bind(created_by)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert exit plan"))
}

/// Ids, codes and counts only: no name, no line text.
fn audit_view(plan: &PlanRow) -> serde_json::Value {
    json!({
        "status": plan.status, "is_default": plan.is_default, "lines": plan.lines.len(),
        "audience": {
            "legal_entities": plan.audience.legal_entity_ids.len(),
            "org_units": plan.audience.org_unit_ids.len(),
            "roles": plan.audience.role_codes.len(),
            "groups": plan.audience.group_ids.len(),
            "include": plan.audience.include.len(),
            "exclude": plan.audience.exclude.len(),
            "min_service_months": plan.audience.min_service_months,
        },
        "escalation_role_id": plan.escalation_role_id, "escalation_days": plan.escalation_days,
    })
}

async fn audit_plan(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    before: Option<&PlanRow>,
    after: &PlanRow,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "exit_plan",
            entity_id: Some(after.id),
            before: before.map(audit_view),
            after: Some(audit_view(after)),
        },
    )
    .await?;
    Ok(())
}

/// A new DRAFT plan (`tasks.rule.manage`). 400 every problem of the content and the audience. Audited.
pub async fn create(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ExitPlanInput,
) -> Result<ExitPlan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let clean = checked(&mut tx, caller, input).await?;
    let rule_id = insert_rule(
        &mut tx,
        &clean.name_ar,
        &clean.name_en,
        &clean.lines,
        (input.escalation_role_id, input.escalation_days),
        input.reassign_allowed.unwrap_or(true),
        caller.principal.membership_id,
    )
    .await?;
    let id = insert_plan(
        &mut tx,
        rule_id,
        &input.audience,
        caller.principal.membership_id,
    )
    .await?;
    let plan = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit_plan(&mut tx, caller, meta, PLAN_CREATED, None, &plan).await?;
    tx.commit().await?;
    Ok(view(plan))
}

/// New content for a DRAFT or PUBLISHED plan (`tasks.rule.manage`); state and default are not changed
/// here. 404; 400 `version` REQUIRED and every problem of the content; 409 `version` STATE_CHANGED,
/// `status` ARCHIVED. A published plan changes for the exits confirmed from now on. Audited.
pub async fn update(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ExitPlanInput,
) -> Result<ExitPlan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let current = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let Some(version) = input.version else {
        return Err(invalid("version", "REQUIRED"));
    };
    if version != current.version {
        return Err(changed());
    }
    if current.status == ExitPlanStatus::Archived {
        return Err(conflict(
            "An archived exit plan is not changed: restore it first.",
            "status",
            "ARCHIVED",
        ));
    }
    let clean = checked(&mut tx, caller, input).await?;
    let moved = sqlx::query(
        "UPDATE exit_plans SET audience = $3, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND version = $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(json!(input.audience))
    .bind(version)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update exit plan"))?
    .rows_affected();
    if moved == 0 {
        return Err(changed());
    }
    sqlx::query(
        "UPDATE task_rules SET name_ar = $3, name_en = $4, lines = $5, escalation_role_id = $6, \
           escalation_days = $7, reassign_allowed = $8, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(current.rule_id)
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(json!(clean.lines))
    .bind(input.escalation_role_id)
    .bind(input.escalation_days)
    .bind(input.reassign_allowed.unwrap_or(current.reassign_allowed))
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update exit plan rule"))?;
    let plan = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit_plan(&mut tx, caller, meta, PLAN_UPDATED, Some(&current), &plan).await?;
    tx.commit().await?;
    Ok(view(plan))
}

/// May a plan go from one state to the other: `Err` = the 409 code on `status`.
fn transition(from: ExitPlanStatus, to: ExitPlanStatus) -> Result<(), &'static str> {
    match (from, to) {
        (from, to) if from == to => Err("NO_CHANGE"),
        // An archived plan is looked at as a draft before it is used again.
        (ExitPlanStatus::Archived, ExitPlanStatus::Published) => Err("ARCHIVED"),
        _ => Ok(()),
    }
}

/// Publishes a plan, takes it back to DRAFT, archives it or restores it to DRAFT (`tasks.rule.manage`).
/// 404; 409 `version` STATE_CHANGED, `status` NO_CHANGE, ARCHIVED (an archived plan is restored to DRAFT
/// first); publishing checks the stored content again (400: a template, role or person it names may be
/// gone). A plan that leaves PUBLISHED stops being the default. Cases already confirmed keep their tasks.
/// Audited.
pub async fn set_status(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ExitPlanStatusInput,
) -> Result<ExitPlan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let current = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if input.version != current.version {
        return Err(changed());
    }
    if let Err(code) = transition(current.status, input.status) {
        return Err(conflict(
            "The exit plan cannot go to this state from the state it is in.",
            "status",
            code,
        ));
    }
    let publish = input.status == ExitPlanStatus::Published;
    if publish {
        let content = rule_input(
            &current.name_ar,
            &current.name_en,
            &current.lines,
            current.escalation_role_id,
            current.escalation_days,
        );
        clean_content(&mut tx, &content, Vec::new()).await?;
    }
    let moved = sqlx::query(
        "UPDATE exit_plans SET status = $3, is_default = is_default AND $4, \
           published_at = CASE WHEN $4 THEN now() ELSE published_at END, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND version = $5",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.status.db_value())
    .bind(publish)
    .bind(input.version)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("move exit plan status"))?
    .rows_affected();
    if moved == 0 {
        return Err(changed());
    }
    // The rule is on exactly while its plan is published.
    sqlx::query(
        "UPDATE task_rules SET enabled = $3, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(current.rule_id)
    .bind(publish)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("switch exit plan rule"))?;
    let plan = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit_plan(
        &mut tx,
        caller,
        meta,
        PLAN_STATUS_SET,
        Some(&current),
        &plan,
    )
    .await?;
    tx.commit().await?;
    Ok(view(plan))
}

/// Makes a PUBLISHED plan the company's default, or takes the mark off (`tasks.rule.manage`). The plan
/// that was the default loses the mark in the same transaction. 404; 409 `version` STATE_CHANGED,
/// `status` NOT_PUBLISHED, `is_default` NO_CHANGE. Audited.
pub async fn set_default(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ExitPlanDefaultInput,
) -> Result<ExitPlan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let current = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if input.version != current.version {
        return Err(changed());
    }
    if input.is_default == current.is_default {
        return Err(conflict(
            "The exit plan already has this default mark.",
            "is_default",
            "NO_CHANGE",
        ));
    }
    if input.is_default && current.status != ExitPlanStatus::Published {
        return Err(conflict(
            "Only a published exit plan can be the default.",
            "status",
            "NOT_PUBLISHED",
        ));
    }
    if input.is_default {
        sqlx::query(
            "UPDATE exit_plans SET is_default = false, version = version + 1 \
             WHERE tenant_id = $1 AND is_default AND id <> $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("clear default exit plan"))?;
    }
    let moved = sqlx::query(
        "UPDATE exit_plans SET is_default = $3, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND version = $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.is_default)
    .bind(input.version)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("mark default exit plan"))?
    .rows_affected();
    if moved == 0 {
        return Err(changed());
    }
    let plan = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit_plan(
        &mut tx,
        caller,
        meta,
        PLAN_DEFAULT_SET,
        Some(&current),
        &plan,
    )
    .await?;
    tx.commit().await?;
    Ok(view(plan))
}

/// `prefix` + `name`, cut to the length a name may have.
fn copy_name(prefix: &str, name: &str) -> String {
    format!("{prefix}{name}").chars().take(NAME_MAX).collect()
}

/// A DRAFT copy of a plan in any state, with the same audience and lines (`tasks.rule.manage`); never the
/// default. The copy is checked when it is saved or published, not here. 404. Audited as a new plan.
pub async fn duplicate(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<ExitPlan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let source = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let rule_id = insert_rule(
        &mut tx,
        &copy_name("نسخة من ", &source.name_ar),
        &copy_name("Copy of ", &source.name_en),
        &source.lines,
        (source.escalation_role_id, source.escalation_days),
        source.reassign_allowed,
        caller.principal.membership_id,
    )
    .await?;
    let copy = insert_plan(
        &mut tx,
        rule_id,
        &source.audience,
        caller.principal.membership_id,
    )
    .await?;
    let plan = load(&mut tx, copy).await?.ok_or_else(AppError::internal)?;
    audit_plan(&mut tx, caller, meta, PLAN_CREATED, None, &plan).await?;
    tx.commit().await?;
    Ok(view(plan))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()
    }

    fn fit_of(
        audience: &Audience,
        is_default: bool,
        employee: Uuid,
        groups: &GroupMembers,
    ) -> Option<ExitPlanMatchedBy> {
        let candidate = AudienceCandidate {
            subject_ref: employee,
            membership_id: None,
            legal_entity_id: None,
            org_units: Vec::new(),
            hire_date: None,
        };
        fit(
            audience,
            is_default,
            &Leaver {
                employee,
                candidate: Some(&candidate),
                roles: &[],
                groups,
                today: day(),
            },
        )
    }

    #[test]
    fn a_plan_fits_by_name_by_its_rules_or_as_the_one_for_everyone() {
        let leaver = Uuid::now_v7();
        let group = Uuid::now_v7();
        let mut members = GroupMembers::new();
        members.insert(group, HashSet::from([leaver]));
        let nobody = GroupMembers::new();

        let everyone = Audience::default();
        assert_eq!(
            fit_of(&everyone, false, leaver, &nobody),
            Some(ExitPlanMatchedBy::Everyone)
        );
        let named = Audience {
            include: vec![leaver],
            ..Audience::default()
        };
        assert_eq!(
            fit_of(&named, false, leaver, &nobody),
            Some(ExitPlanMatchedBy::Named)
        );
        // Only names: for them alone, not for everyone else.
        assert_eq!(fit_of(&named, false, Uuid::now_v7(), &nobody), None);
        let by_group = Audience {
            group_ids: vec![group],
            ..Audience::default()
        };
        assert_eq!(
            fit_of(&by_group, false, leaver, &members),
            Some(ExitPlanMatchedBy::Audience)
        );
        // Not in the group: the plan does not fit, unless it is the default.
        assert_eq!(fit_of(&by_group, false, leaver, &nobody), None);
        assert_eq!(
            fit_of(&by_group, true, leaver, &nobody),
            Some(ExitPlanMatchedBy::Default)
        );
        // Everyone but him: still the plan for everyone for the others, and never his, default or not.
        let without = Audience {
            exclude: vec![leaver],
            ..Audience::default()
        };
        assert_eq!(fit_of(&without, true, leaver, &nobody), None);
        assert_eq!(
            fit_of(&without, false, Uuid::now_v7(), &nobody),
            Some(ExitPlanMatchedBy::Everyone)
        );
    }

    #[test]
    fn the_most_specific_plan_wins_then_the_default_then_the_oldest() {
        use ExitPlanMatchedBy::{Audience as ByRules, Default as ByDefault, Everyone, Named};
        assert_eq!(best(&[]), None);
        assert_eq!(best(&[(None, false), (None, true)]), None);
        assert_eq!(
            best(&[
                (Some(Everyone), false),
                (Some(ByRules), false),
                (Some(Named), false)
            ]),
            Some(2)
        );
        assert_eq!(
            best(&[(Some(ByDefault), true), (Some(Everyone), false)]),
            Some(1)
        );
        // Equal fit: the default first, else the oldest (the first in the list).
        assert_eq!(
            best(&[(Some(ByRules), false), (Some(ByRules), true)]),
            Some(1)
        );
        assert_eq!(
            best(&[(Some(ByRules), false), (Some(ByRules), false)]),
            Some(0)
        );
        assert_eq!(best(&[(None, false), (Some(ByDefault), true)]), Some(1));
    }

    #[test]
    fn a_plan_moves_between_its_states_but_not_from_archived_to_published() {
        use ExitPlanStatus::{Archived, Draft, Published};
        assert_eq!(transition(Draft, Published), Ok(()));
        assert_eq!(transition(Published, Draft), Ok(()));
        assert_eq!(transition(Published, Archived), Ok(()));
        assert_eq!(transition(Draft, Archived), Ok(()));
        assert_eq!(transition(Archived, Draft), Ok(()));
        assert_eq!(transition(Archived, Published), Err("ARCHIVED"));
        assert_eq!(transition(Draft, Draft), Err("NO_CHANGE"));
        for status in [Draft, Published, Archived] {
            assert_eq!(ExitPlanStatus::from_db(status.db_value()), Some(status));
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                json!(status.db_value())
            );
        }
    }

    #[test]
    fn a_plan_line_carries_nothing_that_would_be_skipped_at_every_exit() {
        let line = |extra: serde_json::Value| -> TaskRuleLine {
            let mut base = json!({"title": "Synthetic task", "assignee": {"kind": "SUBJECT_MANAGER"},
                                  "due": {"kind": "AFTER_EVENT", "days": 1}});
            base.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_value(base).unwrap()
        };
        assert_eq!(line_problems(&[line(json!({}))]), Vec::new());
        let problems = line_problems(&[
            line(json!({"blocks_settlement": true})),
            line(json!({
                "condition": {"field": "employee.gender", "op": "eq", "value": "MALE"},
                "termination_reasons": ["RESIGNATION"], "contract_types": ["FIXED_TERM"],
                "assignee": {"kind": "REQUESTER"}, "result_to": [{"kind": "SUBJECT"}, {"kind": "LAST_APPROVER"}]
            })),
        ]);
        assert_eq!(
            problems,
            vec![
                field_error("lines[1].condition", "NOT_ALLOWED"),
                field_error("lines[1].termination_reasons", "NOT_ALLOWED"),
                field_error("lines[1].contract_types", "NOT_ALLOWED"),
                field_error("lines[1].assignee.kind", "NOT_ALLOWED"),
                field_error("lines[1].result_to", "NOT_ALLOWED"),
            ]
        );
        assert_eq!(copy_name("Copy of ", &"x".repeat(200)).chars().count(), 200);
    }
}
