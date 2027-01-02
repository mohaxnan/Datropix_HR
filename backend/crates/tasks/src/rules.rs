//! Automatic task rules (spec 11 §7, §8): an event code from the catalog, a condition, one or more
//! task lines (a plan), escalation. The catalog, the seeded rules and their default assignees and
//! due triggers are DATA (this file's tables + the `task_rules` rows), so a later product inventory
//! changes rows, not engine code. Rule P is fixed by the event: an event with a record target state
//! makes RECORD tasks and cannot be turned off (D1).

use std::sync::LazyLock;

use access::Caller;
use approvals::condition::Condition;
use approvals::form::FormField;
use approvals::request_names::{RequestNames, module_of_type};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::chain_tasks::CHAIN_EVENT;
use crate::exit_plans::EXIT_EVENT;
use crate::model::{
    TaskAssigneeKind, TaskAssigneeSpec, TaskDueKind, TaskDueSpec, TaskEventDef, TaskProofMode,
    TaskRecordType, TaskRule, TaskRuleCondition, TaskRuleInput, TaskRuleLine, TaskRuleList,
    TaskSource,
};
use crate::tasks::{DETAILS_MAX, TITLE_MAX, TITLE_MIN, clean_checklist};
use crate::{
    RULE_MANAGE, Tasks, field_error, invalid, optional_text, query_failed, required_text,
    state_changed,
};

pub const RULE_CREATED: Action = Action::new("tasks.rule.create");
pub const RULE_UPDATED: Action = Action::new("tasks.rule.update");

const NAME_MAX: usize = 200;
const LINES_MAX: usize = 20;
/// Receivers of one line's result.
const RESULT_TO_MAX: usize = 10;
/// All lines as the database measures them (CHECK of migration 0035).
const LINES_BYTES: usize = 64 * 1024;

/// One catalog event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventDef {
    pub code: &'static str,
    pub source: TaskSource,
    /// The record the task links to (and whose state proves it).
    pub record_type: Option<TaskRecordType>,
    /// The record state that proves the task done (Rule P); `None` = checklist / assignee's word.
    pub proof_state: Option<&'static str>,
    pub default_due_days: i32,
    /// A module publishes this event today (others wait for card part A3 / T-0154).
    pub available: bool,
    pub title_key: &'static str,
}

const fn event(
    code: &'static str,
    source: TaskSource,
    record_type: Option<TaskRecordType>,
    proof_state: Option<&'static str>,
    default_due_days: i32,
    available: bool,
    title_key: &'static str,
) -> EventDef {
    EventDef {
        code,
        source,
        record_type,
        proof_state,
        default_due_days,
        available,
        title_key,
    }
}

/// The event catalog (spec 11 §8): REQUEST_APPROVED, then the events of the built-in request kinds
/// (their descriptors, `approvals::kinds`, T-0234), then the module events. The module events of §11.4
/// are listed (not available) until card part A3 publishes them.
pub static CATALOG: LazyLock<Vec<EventDef>> = LazyLock::new(|| {
    let mut catalog = vec![event(
        "REQUEST_APPROVED",
        TaskSource::Request,
        Some(TaskRecordType::Request),
        None,
        3,
        true,
        "tasks.auto.request_follow_up",
    )];
    for (kind, task_event) in approvals::kinds::REQUEST_KINDS
        .iter()
        .filter_map(|kind| Some((kind, kind.task_event?)))
    {
        if catalog.iter().any(|def| def.code == task_event.code) {
            continue;
        }
        // `the_catalog_answers_as_the_old_list` holds the codes: a typo fails there.
        let (Some(source), Some(record_type)) = (
            TaskSource::from_db(task_event.source),
            kind.record_type.and_then(TaskRecordType::from_db),
        ) else {
            tracing::error!(
                event = task_event.code,
                "request kind event with an unknown task source or record type"
            );
            continue;
        };
        catalog.push(event(
            task_event.code,
            source,
            Some(record_type),
            task_event.proof_state,
            task_event.default_due_days,
            task_event.available,
            task_event.title_key,
        ));
    }
    catalog.extend_from_slice(MODULE_EVENTS);
    catalog
});

/// The catalog events that are no approved request of a built-in kind.
const MODULE_EVENTS: &[EventDef] = &[
    event(
        "CUSTODY_REQUEST_APPROVED",
        TaskSource::Custody,
        Some(TaskRecordType::CustodyAssignment),
        Some("ACKNOWLEDGED"),
        3,
        false,
        "tasks.auto.custody_handover",
    ),
    event(
        "CUSTODY_RETURN_REQUESTED",
        TaskSource::Custody,
        Some(TaskRecordType::CustodyAssignment),
        Some("RETURNED"),
        0,
        false,
        "tasks.auto.custody_return",
    ),
    event(
        "VIOLATION_RECORDED",
        TaskSource::Violation,
        Some(TaskRecordType::Violation),
        Some("STATEMENT_SUBMITTED"),
        5,
        false,
        "tasks.auto.violation_statement",
    ),
    event(
        // T-0327: the company chose that HR tells the employee of a recorded violation. TOLD = somebody said so, or he answered.
        "VIOLATION_TO_TELL",
        TaskSource::Violation,
        Some(TaskRecordType::Violation),
        Some("TOLD"),
        2,
        true,
        "tasks.auto.violation_tell",
    ),
    event(
        "OBJECTION_FILED",
        TaskSource::Violation,
        Some(TaskRecordType::Violation),
        Some("OBJECTION_DECIDED"),
        15,
        false,
        "tasks.auto.objection_answer",
    ),
    event(
        "PAYROLL_RUN_CALCULATED",
        TaskSource::Payroll,
        Some(TaskRecordType::PayrollRun),
        Some("REVIEWED"),
        2,
        false,
        "tasks.auto.payroll_review",
    ),
    event(
        // T-0150: published at the lock, and again when a paid month opens again. PAID = nobody is due and nobody
        // says that nothing arrived.
        "PAYROLL_RUN_LOCKED",
        TaskSource::Payroll,
        Some(TaskRecordType::PayrollRun),
        Some("PAID"),
        2,
        true,
        "tasks.auto.payroll_pay",
    ),
    event(
        "DOCUMENT_EXPIRING",
        TaskSource::Document,
        Some(TaskRecordType::IdentityDocument),
        Some("RENEWED"),
        0,
        false,
        "tasks.auto.document_renew",
    ),
    event(
        "EMPLOYEE_HIRED",
        TaskSource::Onboarding,
        Some(TaskRecordType::Employee),
        None,
        3,
        false,
        "tasks.auto.onboarding",
    ),
    // An exit case is confirmed (T-0258). Not offered to the rules: the exit plans own this event
    // (`/v1/exit-plans`), because one leaver gets one plan, not every rule that matches.
    event(
        "EOS_CASE_OPENED",
        TaskSource::Offboarding,
        Some(TaskRecordType::EosSettlement),
        None,
        3,
        false,
        "tasks.auto.offboarding",
    ),
];

pub fn event_def(code: &str) -> Option<&'static EventDef> {
    CATALOG.iter().find(|def| def.code == code)
}

fn to_view(def: &EventDef) -> TaskEventDef {
    TaskEventDef {
        code: def.code.to_owned(),
        source: def.source,
        record_type: def.record_type,
        proof_mode: if def.proof_state.is_some() {
            TaskProofMode::Record
        } else {
            TaskProofMode::OwnWord
        },
        proof_state: def.proof_state.map(str::to_owned),
        default_due_days: def.default_due_days,
        available: def.available,
        title_key: def.title_key.to_owned(),
    }
}

/// (seed code, event, Arabic name, English name, role code of the pool, title pattern, enabled).
type SeedRule = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
);

/// The seeded rules of §8.1 that use events of today. Loans and letters are off until their proof event is
/// published (A3 / T-0154), so no task waits for a proof that cannot come yet.
const SEED_RULES: [SeedRule; 4] = [
    (
        "payroll_pay",
        "PAYROLL_RUN_LOCKED",
        "صرف الرواتب بعد قفل المسير",
        "Pay the salaries after the lock",
        "hr_admin",
        "صرف رواتب الشهر وتسجيل من دُفع له",
        true,
    ),
    (
        // Opens nothing until the company switches `discipline.tell_by_task` on.
        "violation_tell",
        "VIOLATION_TO_TELL",
        "إبلاغ الموظف بالمخالفة",
        "Tell the employee of the violation",
        "hr_officer",
        "إبلاغ {employee} بمخالفة سُجلت عليه",
        true,
    ),
    (
        "loan_disburse",
        "LOAN_APPROVED",
        "صرف السلف المعتمدة",
        "Disburse approved loans",
        "hr_admin",
        "صرف سلفة {employee}",
        false,
    ),
    (
        "letter_issue",
        "LETTER_APPROVED",
        "إصدار الخطابات المعتمدة",
        "Issue approved letters",
        "hr_officer",
        "إصدار خطاب لـ{employee}",
        false,
    ),
];

/// A line that opens with the event: a title, who does it and in how many days; nothing else asked.
pub(crate) fn simple_line(
    title: String,
    details: Option<String>,
    assignee: TaskAssigneeSpec,
    due_days: i32,
) -> TaskRuleLine {
    TaskRuleLine {
        template_id: None,
        title: Some(title),
        details,
        checklist: Vec::new(),
        priority: None,
        assignee,
        due: TaskDueSpec {
            kind: TaskDueKind::AfterEvent,
            days: due_days,
        },
        blocks_settlement: false,
        termination_reasons: Vec::new(),
        contract_types: Vec::new(),
        after: None,
        condition: None,
        result_fields: Vec::new(),
        result_to: Vec::new(),
    }
}

/// Inserts the seeded rules of this company that are missing (idempotent; a missing role skips
/// its rule). Escalation goes to the HR admin role.
pub(crate) async fn ensure_seeded(tx: &mut TenantTx) -> Result<(), AppError> {
    let escalation = access::roles::find_role(tx, "hr_admin")
        .await?
        .map(|role| role.id);
    for (code, event_code, name_ar, name_en, role, title, enabled) in SEED_RULES {
        let Some(role) = access::roles::find_role(tx, role).await? else {
            continue;
        };
        let Some(def) = event_def(event_code) else {
            continue;
        };
        let line = simple_line(
            title.to_owned(),
            None,
            TaskAssigneeSpec {
                kind: TaskAssigneeKind::Role,
                membership_id: None,
                role_id: Some(role.id),
            },
            def.default_due_days,
        );
        sqlx::query(
            "INSERT INTO task_rules (tenant_id, seed_code, event_code, name_ar, name_en, lines, escalation_role_id, enabled) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (tenant_id, seed_code) DO NOTHING",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .bind(event_code)
        .bind(name_ar)
        .bind(name_en)
        .bind(json!([line]))
        .bind(escalation)
        .bind(enabled)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed task rule"))?;
    }
    Ok(())
}

/// One rule as the engine reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuleRow {
    pub id: Uuid,
    pub event_code: String,
    pub name_ar: String,
    pub name_en: String,
    pub condition: Option<TaskRuleCondition>,
    pub lines: Vec<TaskRuleLine>,
    pub escalation_role_id: Option<Uuid>,
    pub escalation_days: Option<i32>,
    pub reassign_allowed: bool,
    pub enabled: bool,
    pub seeded: bool,
    pub version: i32,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

macro_rules! rule_columns {
    () => {
        "id, event_code, name_ar, name_en, condition, lines, escalation_role_id, escalation_days, reassign_allowed, \
         enabled, seed_code, version, updated_at"
    };
}

fn to_rule(row: &PgRow) -> Result<RuleRow, sqlx::Error> {
    let condition: Option<serde_json::Value> = row.try_get("condition")?;
    let lines: serde_json::Value = row.try_get("lines")?;
    let seed: Option<String> = row.try_get("seed_code")?;
    Ok(RuleRow {
        id: row.try_get("id")?,
        event_code: row.try_get("event_code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        condition: condition.and_then(|value| serde_json::from_value(value).ok()),
        lines: serde_json::from_value(lines)
            .map_err(|_| sqlx::Error::Decode("rule lines".into()))?,
        escalation_role_id: row.try_get("escalation_role_id")?,
        escalation_days: row.try_get("escalation_days")?,
        reassign_allowed: row.try_get("reassign_allowed")?,
        enabled: row.try_get("enabled")?,
        seeded: seed.is_some(),
        version: row.try_get("version")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn view(rule: &RuleRow) -> TaskRule {
    let def = event_def(&rule.event_code);
    let proof_state = def.and_then(|def| def.proof_state);
    let proof_mode = match proof_state {
        Some(_) => TaskProofMode::Record,
        None if rule
            .lines
            .first()
            .is_some_and(|line| !line.checklist.is_empty() && line.result_fields.is_empty()) =>
        {
            TaskProofMode::Checklist
        }
        None => TaskProofMode::OwnWord,
    };
    TaskRule {
        id: rule.id,
        event_code: rule.event_code.clone(),
        name_ar: rule.name_ar.clone(),
        name_en: rule.name_en.clone(),
        condition: rule.condition.clone(),
        lines: rule.lines.clone(),
        proof_mode,
        proof_state: proof_state.map(str::to_owned),
        escalation_role_id: rule.escalation_role_id,
        escalation_days: rule.escalation_days,
        reassign_allowed: rule.reassign_allowed,
        enabled: rule.enabled,
        seeded: rule.seeded,
        updated_at: Timestamp::from_datetime(rule.updated_at),
        version: rule.version,
    }
}

/// The enabled rules of `event_code` (the engine; no permission check).
pub(crate) async fn enabled_rules(
    tx: &mut TenantTx,
    event_code: &str,
) -> Result<Vec<RuleRow>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        rule_columns!(),
        " FROM task_rules WHERE tenant_id = $1 AND event_code = $2 AND enabled ORDER BY created_at, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(event_code)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read enabled task rules"))?;
    rows.iter()
        .map(to_rule)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task rule"))
}

/// The rule of approval path `chain_id`, without lines: [`crate::chain_tasks`] knows its tasks.
pub(crate) async fn of_chain(
    tx: &mut TenantTx,
    chain_id: Uuid,
) -> Result<Option<RuleRow>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        rule_columns!(),
        " FROM task_rules WHERE tenant_id = $1 AND chain_id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the rule of a path"))?;
    row.as_ref()
        .map(to_rule)
        .transpose()
        .map_err(query_failed("decode task rule"))
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<RuleRow>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        rule_columns!(),
        " FROM task_rules WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("load task rule"))?;
    row.as_ref()
        .map(to_rule)
        .transpose()
        .map_err(query_failed("decode task rule"))
}

/// Does the rule act on an approved request of type `code`, owned by `module`: its event fires for
/// such a request, and it names the type or none.
fn acts_on(rule: &RuleRow, code: &str, module: Option<&str>) -> bool {
    let named = rule
        .condition
        .as_ref()
        .map(|condition| condition.request_type_codes.as_slice())
        .unwrap_or_default();
    crate::engine::request_events(module).contains(&rule.event_code.as_str())
        && (named.is_empty() || named.iter().any(|one| one == code))
}

/// The rules and the event catalog (`tasks.rule.manage`); with `request_type_code` only the rules
/// that act on an approved request of that type (T-0199: the request designer shows them). Seeds
/// templates and rules on first use.
pub async fn list(
    module: &Tasks,
    caller: &Caller<'_>,
    request_type_code: Option<&str>,
) -> Result<TaskRuleList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    crate::templates::ensure_seeded(&mut tx).await?;
    ensure_seeded(&mut tx).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        rule_columns!(),
        " FROM task_rules WHERE tenant_id = $1 AND event_code <> $2 AND chain_id IS NULL ORDER BY created_at, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(EXIT_EVENT)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list task rules"))?;
    let rules = rows
        .iter()
        .map(to_rule)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task rule"))?;
    let module = match request_type_code {
        Some(code) => module_of_type(&mut tx, code).await?,
        None => None,
    };
    tx.commit().await?;
    Ok(TaskRuleList {
        items: rules
            .iter()
            .filter(|rule| {
                request_type_code.is_none_or(|code| acts_on(rule, code, module.as_deref()))
            })
            .map(view)
            .collect(),
        events: CATALOG.iter().map(to_view).collect(),
    })
}

/// A checked rule input.
pub(crate) struct Clean {
    pub(crate) name_ar: String,
    pub(crate) name_en: String,
    pub(crate) condition: Option<TaskRuleCondition>,
    pub(crate) lines: Vec<TaskRuleLine>,
}

/// 400 `event_code` USE_EXIT_PLANS: the lines of an exit plan are kept with the plan
/// (`/v1/exit-plans`, [`crate::exit_plans`]), which also decides which one plan a leaver gets.
fn refuse_exit_event(event_code: &str) -> Result<(), AppError> {
    if event_code == EXIT_EVENT {
        return Err(invalid("event_code", "USE_EXIT_PLANS"));
    }
    Ok(())
}

pub(crate) async fn clean(tx: &mut TenantTx, input: &TaskRuleInput) -> Result<Clean, AppError> {
    let mut problems = Vec::new();
    if event_def(&input.event_code).is_none() {
        problems.push(field_error("event_code", "UNKNOWN"));
    }
    let name_ar = required_text(&input.name_ar, "name_ar", 1, NAME_MAX, &mut problems);
    let name_en = required_text(&input.name_en, "name_en", 1, NAME_MAX, &mut problems);
    if input.lines.is_empty() {
        problems.push(field_error("lines", "REQUIRED"));
    } else if input.lines.len() > LINES_MAX {
        problems.push(field_error("lines", "TOO_MANY"));
    }
    let by_record = event_def(&input.event_code).is_some_and(|def| def.proof_state.is_some());
    // What the conditions may ask about the request; an event without a request has nothing to check.
    let asked_about = crate::engine::module_of_event(&input.event_code)
        .filter(|_| input.lines.iter().any(|line| line.condition.is_some()));
    let names = if let Some(module) = asked_about {
        let codes = input
            .condition
            .as_ref()
            .map(|condition| condition.request_type_codes.as_slice())
            .unwrap_or_default();
        Some(RequestNames::load(tx, codes, module).await?)
    } else {
        None
    };
    let mut lines = Vec::with_capacity(input.lines.len());
    // What each line's task asks for: its own fields, else its template's.
    let mut asked: Vec<Vec<FormField>> = Vec::with_capacity(input.lines.len());
    for (index, line) in input.lines.iter().enumerate() {
        let field = format!("lines[{index}]");
        let title = optional_text(
            line.title.as_deref(),
            &format!("{field}.title"),
            TITLE_MAX,
            &mut problems,
        );
        let mut asks = Vec::new();
        match (&line.template_id, &title) {
            (Some(template), _) => match crate::templates::require_active(tx, *template).await {
                Ok(template) => asks = template.result_fields,
                Err(_) => {
                    problems.push(field_error(format!("{field}.template_id"), "NOT_FOUND"));
                }
            },
            (None, Some(title)) => {
                if title.chars().count() < TITLE_MIN {
                    problems.push(field_error(format!("{field}.title"), "TOO_SHORT"));
                }
                if !crate::templates::placeholders_ok(title) {
                    problems.push(field_error(format!("{field}.title"), "UNKNOWN_PLACEHOLDER"));
                }
            }
            (None, None) => problems.push(field_error(format!("{field}.title"), "REQUIRED")),
        }
        let details = optional_text(
            line.details.as_deref(),
            &format!("{field}.details"),
            DETAILS_MAX,
            &mut problems,
        );
        let checklist = clean_checklist(
            &line.checklist,
            &format!("{field}.checklist"),
            &mut problems,
        );
        crate::templates::check_assignee_spec(
            tx,
            &line.assignee,
            &format!("{field}.assignee"),
            &mut problems,
        )
        .await?;
        let due_ok = match line.due.kind {
            TaskDueKind::AfterEvent => (0..=365).contains(&line.due.days),
            TaskDueKind::EventDate => (-365..=365).contains(&line.due.days),
        };
        if !due_ok {
            problems.push(field_error(format!("{field}.due.days"), "OUT_OF_RANGE"));
        }
        for (key, codes) in [
            ("termination_reasons", &line.termination_reasons),
            ("contract_types", &line.contract_types),
        ] {
            if codes.len() > 20 || codes.iter().any(|code| !alerts::kinds::is_enum_code(code)) {
                problems.push(field_error(format!("{field}.{key}"), "INVALID_VALUE"));
            }
        }
        let result_fields = crate::results::clean_fields(
            &line.result_fields,
            &format!("{field}.result_fields"),
            &mut problems,
        );
        if !result_fields.is_empty() {
            asks.clone_from(&result_fields);
        }
        // A task its record closes has nobody at the form.
        if by_record && !asks.is_empty() {
            problems.push(field_error(format!("{field}.result_fields"), "NOT_ALLOWED"));
        }
        if line.result_to.len() > RESULT_TO_MAX {
            problems.push(field_error(format!("{field}.result_to"), "TOO_MANY"));
        } else {
            for (at, spec) in line.result_to.iter().enumerate() {
                crate::templates::check_assignee_spec(
                    tx,
                    spec,
                    &format!("{field}.result_to[{at}]"),
                    &mut problems,
                )
                .await?;
            }
        }
        // What the line before asks for. Only a line above counts, so a plan cannot loop.
        let parent = line.after.and_then(|after| {
            usize::try_from(after.line)
                .ok()
                .and_then(|above| asked.get(above))
        });
        // What comes after a task is decided on the facts of a request: a record event has none.
        if line.after.is_some()
            && matches!(input.event_code.as_str(), "PAYROLL_RUN_LOCKED" | EXIT_EVENT)
        {
            problems.push(field_error(format!("{field}.after.line"), "NOT_ALLOWED"));
        } else if line.after.is_some() && parent.is_none() {
            problems.push(field_error(format!("{field}.after.line"), "NOT_ABOVE"));
        } else {
            check_condition(
                line.condition.as_ref(),
                parent.map(Vec::as_slice),
                names.as_ref(),
                &field,
                &mut problems,
            );
        }
        asked.push(asks);
        lines.push(TaskRuleLine {
            template_id: line.template_id,
            title,
            details,
            checklist,
            priority: line.priority,
            assignee: line.assignee,
            due: line.due,
            blocks_settlement: line.blocks_settlement,
            termination_reasons: line.termination_reasons.clone(),
            contract_types: line.contract_types.clone(),
            after: line.after,
            condition: line.condition.clone(),
            result_fields,
            result_to: line.result_to.clone(),
        });
    }
    if stored_bytes(&lines) > LINES_BYTES {
        problems.push(field_error("lines", "TOO_LARGE"));
    }
    if let Some(condition) = &input.condition {
        if condition
            .request_type_codes
            .iter()
            .any(|code| !alerts::kinds::is_code(code))
            || condition.request_type_codes.len() > 50
        {
            problems.push(field_error("condition.request_type_codes", "INVALID_VALUE"));
        }
        if condition.legal_entity_ids.len() > 50 || condition.org_unit_ids.len() > 50 {
            problems.push(field_error("condition", "TOO_MANY"));
        }
        if condition
            .min_amount
            .is_some_and(|amount| amount.halalas() < 0)
        {
            problems.push(field_error("condition.min_amount", "OUT_OF_RANGE"));
        }
    }
    if input
        .escalation_days
        .is_some_and(|days| !(1..=60).contains(&days))
    {
        problems.push(field_error("escalation_days", "OUT_OF_RANGE"));
    }
    if let Some(role) = input.escalation_role_id
        && access::pools::names(tx, &[role]).await?.is_empty()
    {
        problems.push(field_error("escalation_role_id", "NOT_FOUND"));
    }
    if problems.is_empty() {
        Ok(Clean {
            name_ar,
            name_en,
            condition: input.condition.clone(),
            lines,
        })
    } else {
        Err(AppError::validation(problems))
    }
}

/// Checks the condition of the line at `field`. `parent` = what the line before it asks for; a line
/// that opens with the event cannot name `result.*`. `names` = what the request may be asked about.
fn check_condition(
    condition: Option<&serde_json::Value>,
    parent: Option<&[FormField]>,
    names: Option<&RequestNames>,
    field: &str,
    problems: &mut Vec<kernel::FieldError>,
) {
    let Some(condition) = condition else {
        return;
    };
    let parsed = match parent {
        Some(_) => Condition::parse_with_result(condition),
        None => Condition::parse(condition),
    };
    match parsed {
        Ok(condition) => {
            let known = parent.is_none_or(|fields| {
                approvals::designer::result_condition_fits(&condition, fields)
            }) && names.is_none_or(|names| names.fit(&condition));
            if !known {
                problems.push(field_error(format!("{field}.condition"), "UNKNOWN_FIELD"));
            }
        }
        Err(error) => problems.extend(
            error
                .details
                .iter()
                .map(|detail| field_error(format!("{field}.{}", detail.field), &detail.code)),
        ),
    }
}

/// At least the size of `lines` as stored: jsonb prints a space after every `:` and `,`.
fn stored_bytes(lines: &[TaskRuleLine]) -> usize {
    let text = json!(lines).to_string();
    text.len() + text.matches([':', ',']).count()
}

async fn audit_rule(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    rule: &RuleRow,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "task_rule",
            entity_id: Some(rule.id),
            before: None,
            after: Some(json!({
                "event_code": rule.event_code, "enabled": rule.enabled, "lines": rule.lines.len(),
                "escalation_role_id": rule.escalation_role_id, "escalation_days": rule.escalation_days,
            })),
        },
    )
    .await?;
    Ok(())
}

/// A new rule (`tasks.rule.manage`, scope ALL); applies to new events only. Audited.
pub async fn create(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TaskRuleInput,
) -> Result<TaskRule, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    refuse_exit_event(&input.event_code)?;
    let clean = clean(&mut tx, input).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, condition, lines, escalation_role_id, \
           escalation_days, reassign_allowed, enabled, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.event_code)
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(clean.condition.as_ref().map(|c| json!(c)))
    .bind(json!(clean.lines))
    .bind(input.escalation_role_id)
    .bind(input.escalation_days)
    .bind(input.reassign_allowed.unwrap_or(true))
    .bind(input.enabled.unwrap_or(true))
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert task rule"))?;
    let rule = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit_rule(&mut tx, caller, meta, RULE_CREATED, &rule).await?;
    tx.commit().await?;
    Ok(view(&rule))
}

/// Edits a rule (`tasks.rule.manage`). The event never changes (422 `event_code` IMMUTABLE); 409
/// STATE_CHANGED on a stale `version`. Applies to new events only. Audited.
pub async fn update(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TaskRuleInput,
) -> Result<TaskRule, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let current = load(&mut tx, id)
        .await?
        .filter(|rule| rule.event_code != CHAIN_EVENT)
        .ok_or_else(AppError::not_found)?;
    refuse_exit_event(&current.event_code)?;
    if input.event_code != current.event_code {
        return Err(invalid("event_code", "IMMUTABLE"));
    }
    if input
        .version
        .is_some_and(|version| version != current.version)
    {
        return Err(state_changed());
    }
    let clean = clean(&mut tx, input).await?;
    let changed = sqlx::query(
        "UPDATE task_rules SET name_ar = $3, name_en = $4, condition = $5, lines = $6, escalation_role_id = $7, \
           escalation_days = $8, reassign_allowed = $9, enabled = $10, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND version = $11",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(clean.condition.as_ref().map(|c| json!(c)))
    .bind(json!(clean.lines))
    .bind(input.escalation_role_id)
    .bind(input.escalation_days)
    .bind(input.reassign_allowed.unwrap_or(current.reassign_allowed))
    .bind(input.enabled.unwrap_or(current.enabled))
    .bind(current.version)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update task rule"))?
    .rows_affected();
    if changed == 0 {
        return Err(state_changed());
    }
    let rule = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit_rule(&mut tx, caller, meta, RULE_UPDATED, &rule).await?;
    tx.commit().await?;
    Ok(view(&rule))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_condition_names_only_what_the_line_before_asks_for() {
        let fields: Vec<FormField> = serde_json::from_value(json!([
            {"key": "f1", "field_type": "YES_NO", "label_ar": "س", "label_en": "x"},
            {"key": "f2", "field_type": "SHORT_TEXT", "label_ar": "س", "label_en": "x"}
        ]))
        .unwrap();
        let check = |condition: serde_json::Value, parent: Option<&[FormField]>| {
            let mut problems = Vec::new();
            check_condition(Some(&condition), parent, None, "lines[1]", &mut problems);
            problems
        };
        let on = |field: &str| json!({"field": field, "op": "eq", "value": true});
        assert_eq!(check(on("result.f1"), Some(&fields)), vec![]);
        assert_eq!(check(on("request.urgent"), None), vec![]);
        let unknown = vec![field_error("lines[1].condition", "UNKNOWN_FIELD")];
        assert_eq!(check(on("result.f9"), Some(&fields)), unknown);
        // Free text is never a condition fact.
        assert_eq!(check(on("result.f2"), Some(&fields)), unknown);
        assert_eq!(
            check(on("result.f1"), None),
            vec![field_error("lines[1].condition", "RESULT_NOT_ALLOWED")]
        );
        assert_eq!(
            check(json!({"field": "request.days", "op": "about"}), None),
            vec![field_error("lines[1].condition.op", "INVALID_VALUE")]
        );
    }

    #[test]
    fn the_catalog_is_consistent() {
        let mut codes: Vec<&str> = CATALOG.iter().map(|def| def.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), CATALOG.len());
        for def in CATALOG.iter() {
            assert!(def.code.chars().all(|c| c.is_ascii_uppercase() || c == '_'));
            // Rule P needs a record to read the state from.
            assert!(def.proof_state.is_none() || def.record_type.is_some());
            assert!(def.title_key.starts_with("tasks.auto."));
        }
        for (_, event_code, _, _, _, title, _) in SEED_RULES {
            assert!(event_def(event_code).is_some());
            assert!(crate::templates::placeholders_ok(title));
        }
        // Every event of a request kind made it in (an unknown source or record type would drop it).
        for kind in approvals::kinds::REQUEST_KINDS {
            if let Some(task_event) = kind.task_event {
                let def = event_def(task_event.code).unwrap();
                assert_eq!(Some(def.source.db_value()), Some(task_event.source));
                assert_eq!(def.record_type.map(|r| r.db_value()), kind.record_type);
            }
        }
    }

    /// T-0234: the request part of the catalog was a hand list; the descriptors give the same catalog,
    /// in the same order. Kept until the old lists are gone everywhere.
    #[test]
    fn the_catalog_answers_as_the_old_list() {
        let old_request_part = [
            event(
                "REQUEST_APPROVED",
                TaskSource::Request,
                Some(TaskRecordType::Request),
                None,
                3,
                true,
                "tasks.auto.request_follow_up",
            ),
            event(
                "LEAVE_APPROVED",
                TaskSource::Leave,
                Some(TaskRecordType::LeaveRequest),
                None,
                1,
                true,
                "tasks.auto.leave_follow_up",
            ),
            event(
                "LOAN_APPROVED",
                TaskSource::Loan,
                Some(TaskRecordType::Loan),
                Some("DISBURSED"),
                3,
                false,
                "tasks.auto.loan_disburse",
            ),
            event(
                "LETTER_APPROVED",
                TaskSource::Letter,
                Some(TaskRecordType::Letter),
                Some("ISSUED"),
                2,
                false,
                "tasks.auto.letter_issue",
            ),
        ];
        let old: Vec<EventDef> = old_request_part
            .iter()
            .chain(MODULE_EVENTS)
            .copied()
            .collect();
        assert_eq!(*CATALOG, old);
        assert_eq!(CATALOG.len(), 14);
    }
}
