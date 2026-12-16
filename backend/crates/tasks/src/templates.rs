//! Task templates (spec 11 §6): name, title pattern with placeholders from a fixed list, details,
//! priority, due offset, default assignee, checklist. Archived, never deleted. The seeded templates
//! (our own wording) are inserted per company on first use, then edited like any other.

use access::Caller;
use approvals::form::FormField;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, FieldError, Timestamp};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::model::{
    TaskAssigneeKind, TaskAssigneeSpec, TaskPriority, TaskTemplate, TaskTemplateInput,
    TaskTemplateList,
};
use crate::tasks::{DETAILS_MAX, TITLE_MAX, TITLE_MIN, clean_checklist};
use crate::{
    TASK_CREATE, TEMPLATE_MANAGE, Tasks, field_error, invalid, optional_text, query_failed,
    required_text, state_changed,
};

pub const TEMPLATE_CREATED: Action = Action::new("tasks.template.create");
pub const TEMPLATE_UPDATED: Action = Action::new("tasks.template.update");
pub const TEMPLATE_ARCHIVED: Action = Action::new("tasks.template.archive");

/// The placeholders a title pattern may use.
pub const PLACEHOLDERS: [&str; 3] = ["{employee}", "{record_number}", "{date}"];
const NAME_MAX: usize = 200;

/// (seed code, Arabic name, English name, title pattern, due offset days, checklist).
type Seed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    i32,
    &'static [&'static str],
);

/// The seeded templates of spec 11 §6 (our own wording; editable by each company).
const SEEDS: [Seed; 5] = [
    (
        "new_hire_desk",
        "تجهيز مكتب وجهاز موظف جديد",
        "Prepare a new employee's desk and device",
        "تجهيز مكتب وجهاز {employee}",
        3,
        &["تجهيز المكتب", "تجهيز الجهاز", "تسليم الجهاز للموظف"],
    ),
    (
        "system_accounts",
        "إنشاء حسابات الأنظمة",
        "Create system accounts",
        "إنشاء حسابات الأنظمة لـ{employee}",
        2,
        &["البريد الإلكتروني", "نظام الموارد البشرية", "أنظمة القسم"],
    ),
    (
        "orientation",
        "جلسة تعريف بالشركة",
        "Company orientation session",
        "جلسة تعريف بالشركة لـ{employee}",
        5,
        &[],
    ),
    (
        "document_renewal",
        "تجديد وثيقة قاربت على الانتهاء",
        "Renew a document that is about to expire",
        "تجديد وثيقة {employee}",
        7,
        &[],
    ),
    (
        "leaver_custody",
        "استلام عهدة من موظف مغادر",
        "Collect custody from a leaving employee",
        "استلام عهدة {employee}",
        3,
        &[],
    ),
];

/// Inserts the seeded templates of this company that are missing (idempotent).
pub(crate) async fn ensure_seeded(tx: &mut TenantTx) -> Result<(), AppError> {
    for (code, name_ar, name_en, pattern, due, checklist) in SEEDS {
        sqlx::query(
            "INSERT INTO task_templates (tenant_id, seed_code, name_ar, name_en, title_pattern, due_offset_days, checklist) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (tenant_id, seed_code) DO NOTHING",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .bind(name_ar)
        .bind(name_en)
        .bind(pattern)
        .bind(due)
        .bind(json!(checklist))
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed task template"))?;
    }
    Ok(())
}

macro_rules! template_columns {
    () => {
        "t.id, t.seed_code, t.name_ar, t.name_en, t.title_pattern, t.details, t.priority, t.due_offset_days, \
         t.assignee_kind, t.assignee_membership_id, t.assignee_role_id, t.checklist, t.archived_at, t.version, \
         t.updated_at, t.result_fields, \
         (SELECT count(*) FROM task_rules r WHERE r.tenant_id = t.tenant_id \
            AND r.lines @> jsonb_build_array(jsonb_build_object('template_id', t.id::text))) AS used_by_rules, \
         (SELECT count(*) FROM tasks k WHERE k.tenant_id = t.tenant_id AND k.template_id = t.id) AS used_by_tasks"
    };
}

pub(crate) fn assignee_of(row: &PgRow) -> Result<Option<TaskAssigneeSpec>, sqlx::Error> {
    let kind: Option<String> = row.try_get("assignee_kind")?;
    Ok(kind
        .and_then(|kind| TaskAssigneeKind::from_db(&kind))
        .map(|kind| TaskAssigneeSpec {
            kind,
            membership_id: row.try_get("assignee_membership_id").ok().flatten(),
            role_id: row.try_get("assignee_role_id").ok().flatten(),
        }))
}

fn to_template(row: &PgRow) -> Result<TaskTemplate, sqlx::Error> {
    let seed: Option<String> = row.try_get("seed_code")?;
    let priority: String = row.try_get("priority")?;
    let checklist: serde_json::Value = row.try_get("checklist")?;
    let result_fields: serde_json::Value = row.try_get("result_fields")?;
    let archived: Option<chrono::DateTime<chrono::Utc>> = row.try_get("archived_at")?;
    Ok(TaskTemplate {
        id: row.try_get("id")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        title_pattern: row.try_get("title_pattern")?,
        details: row.try_get("details")?,
        priority: TaskPriority::from_db(&priority).unwrap_or(TaskPriority::Normal),
        due_offset_days: row.try_get("due_offset_days")?,
        assignee: assignee_of(row)?,
        checklist: serde_json::from_value(checklist).unwrap_or_default(),
        seeded: seed.is_some(),
        archived_at: archived.map(Timestamp::from_datetime),
        used_by_rules: row.try_get("used_by_rules")?,
        used_by_tasks: row.try_get("used_by_tasks")?,
        updated_at: Timestamp::from_datetime(row.try_get("updated_at")?),
        version: row.try_get("version")?,
        result_fields: serde_json::from_value(result_fields)
            .map_err(|_| sqlx::Error::Decode("template result fields".into()))?,
    })
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<TaskTemplate>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        template_columns!(),
        " FROM task_templates t WHERE t.tenant_id = $1 AND t.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("load task template"))?;
    row.as_ref()
        .map(to_template)
        .transpose()
        .map_err(query_failed("decode task template"))
}

/// 422 `template_id` NOT_FOUND unless the template exists and is not archived.
pub(crate) async fn require_active(tx: &mut TenantTx, id: Uuid) -> Result<TaskTemplate, AppError> {
    load(tx, id)
        .await?
        .filter(|template| template.archived_at.is_none())
        .ok_or_else(|| invalid("template_id", "NOT_FOUND"))
}

/// Replaces the placeholders of `pattern`; the result is cut to the title length.
pub(crate) fn render(
    pattern: &str,
    employee: Option<&str>,
    record_number: Option<&str>,
    date: Option<&str>,
) -> String {
    let title = pattern
        .replace("{employee}", employee.unwrap_or(""))
        .replace("{record_number}", record_number.unwrap_or(""))
        .replace("{date}", date.unwrap_or(""));
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = title.chars().take(TITLE_MAX).collect();
    if title.chars().count() < TITLE_MIN {
        pattern.chars().take(TITLE_MAX).collect()
    } else {
        title
    }
}

/// Every `{…}` of `pattern` is a known placeholder.
pub(crate) fn placeholders_ok(pattern: &str) -> bool {
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        let Some(len) = rest[start..].find('}') else {
            return false;
        };
        if !PLACEHOLDERS.contains(&&rest[start..=start + len]) {
            return false;
        }
        rest = &rest[start + len + 1..];
    }
    true
}

/// Checks an assignee spec (field prefix `field`): PERSON needs an active member, ROLE an existing
/// role, the other kinds nothing.
pub(crate) async fn check_assignee_spec(
    tx: &mut TenantTx,
    spec: &TaskAssigneeSpec,
    field: &str,
    problems: &mut Vec<FieldError>,
) -> Result<(), AppError> {
    match spec.kind {
        TaskAssigneeKind::Person => match spec.membership_id {
            Some(member) if access::pools::is_active_member(tx, member).await? => {}
            Some(_) => problems.push(field_error(format!("{field}.membership_id"), "NOT_FOUND")),
            None => problems.push(field_error(format!("{field}.membership_id"), "REQUIRED")),
        },
        TaskAssigneeKind::Role => match spec.role_id {
            Some(role) if !access::pools::names(tx, &[role]).await?.is_empty() => {}
            Some(_) => problems.push(field_error(format!("{field}.role_id"), "NOT_FOUND")),
            None => problems.push(field_error(format!("{field}.role_id"), "REQUIRED")),
        },
        TaskAssigneeKind::SubjectManager
        | TaskAssigneeKind::Subject
        | TaskAssigneeKind::LastApprover
        | TaskAssigneeKind::Requester => {}
    }
    Ok(())
}

/// Templates by name (`tasks.task.create` or `tasks.template.manage`); archived ones on request.
pub async fn list(
    module: &Tasks,
    caller: &Caller<'_>,
    include_archived: bool,
) -> Result<TaskTemplateList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    if crate::reach::grants(&mut tx, caller, TEMPLATE_MANAGE)
        .await?
        .is_empty()
    {
        caller.grants(&mut tx, TASK_CREATE).await?;
    }
    ensure_seeded(&mut tx).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        template_columns!(),
        " FROM task_templates t WHERE t.tenant_id = $1 AND ($2 OR t.archived_at IS NULL) ORDER BY t.name_ar, t.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(include_archived)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list task templates"))?;
    let items = rows
        .iter()
        .map(to_template)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task template"))?;
    tx.commit().await?;
    Ok(TaskTemplateList { items })
}

struct Clean {
    name_ar: String,
    name_en: String,
    pattern: String,
    details: Option<String>,
    checklist: Vec<String>,
    result_fields: Vec<FormField>,
}

async fn clean(tx: &mut TenantTx, input: &TaskTemplateInput) -> Result<Clean, AppError> {
    let mut problems = Vec::new();
    let name_ar = required_text(&input.name_ar, "name_ar", 1, NAME_MAX, &mut problems);
    let name_en = required_text(&input.name_en, "name_en", 1, NAME_MAX, &mut problems);
    let pattern = required_text(
        &input.title_pattern,
        "title_pattern",
        TITLE_MIN,
        TITLE_MAX,
        &mut problems,
    );
    if !placeholders_ok(&pattern) {
        problems.push(field_error("title_pattern", "UNKNOWN_PLACEHOLDER"));
    }
    let details = optional_text(
        input.details.as_deref(),
        "details",
        DETAILS_MAX,
        &mut problems,
    );
    if input
        .due_offset_days
        .is_some_and(|days| !(0..=365).contains(&days))
    {
        problems.push(field_error("due_offset_days", "OUT_OF_RANGE"));
    }
    let checklist = clean_checklist(&input.checklist, "checklist", &mut problems);
    let result_fields =
        crate::results::clean_fields(&input.result_fields, "result_fields", &mut problems);
    if let Some(spec) = &input.assignee {
        check_assignee_spec(tx, spec, "assignee", &mut problems).await?;
    }
    if problems.is_empty() {
        Ok(Clean {
            name_ar,
            name_en,
            pattern,
            details,
            checklist,
            result_fields,
        })
    } else {
        Err(AppError::validation(problems))
    }
}

async fn audit_template(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "task_template",
            entity_id: Some(id),
            before: None,
            after: Some(json!({ "template_id": id })),
        },
    )
    .await?;
    Ok(())
}

/// A new template (`tasks.template.manage`, scope ALL). Audited.
pub async fn create(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TaskTemplateInput,
) -> Result<TaskTemplate, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_MANAGE).await?;
    let clean = clean(&mut tx, input).await?;
    let spec = input.assignee;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern, details, priority, due_offset_days, \
           assignee_kind, assignee_membership_id, assignee_role_id, checklist, created_by_membership_id, result_fields) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(&clean.pattern)
    .bind(&clean.details)
    .bind(input.priority.unwrap_or(TaskPriority::Normal).db_value())
    .bind(input.due_offset_days)
    .bind(spec.map(|s| s.kind.db_value()))
    .bind(spec.filter(|s| s.kind == TaskAssigneeKind::Person).and_then(|s| s.membership_id))
    .bind(spec.filter(|s| s.kind == TaskAssigneeKind::Role).and_then(|s| s.role_id))
    .bind(json!(clean.checklist))
    .bind(caller.principal.membership_id)
    .bind(json!(clean.result_fields))
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert task template"))?;
    audit_template(&mut tx, caller, meta, TEMPLATE_CREATED, id).await?;
    let template = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(template)
}

/// Edits a template (`tasks.template.manage`); 409 STATE_CHANGED on a stale `version`. Audited.
pub async fn update(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TaskTemplateInput,
) -> Result<TaskTemplate, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_MANAGE).await?;
    let current = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if input
        .version
        .is_some_and(|version| version != current.version)
    {
        return Err(state_changed());
    }
    let clean = clean(&mut tx, input).await?;
    let spec = input.assignee;
    let changed = sqlx::query(
        "UPDATE task_templates SET name_ar = $3, name_en = $4, title_pattern = $5, details = $6, priority = $7, \
           due_offset_days = $8, assignee_kind = $9, assignee_membership_id = $10, assignee_role_id = $11, \
           checklist = $12, result_fields = $14, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND version = $13",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(&clean.pattern)
    .bind(&clean.details)
    .bind(input.priority.unwrap_or(TaskPriority::Normal).db_value())
    .bind(input.due_offset_days)
    .bind(spec.map(|s| s.kind.db_value()))
    .bind(spec.filter(|s| s.kind == TaskAssigneeKind::Person).and_then(|s| s.membership_id))
    .bind(spec.filter(|s| s.kind == TaskAssigneeKind::Role).and_then(|s| s.role_id))
    .bind(json!(clean.checklist))
    .bind(current.version)
    .bind(json!(clean.result_fields))
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update task template"))?
    .rows_affected();
    if changed == 0 {
        return Err(state_changed());
    }
    audit_template(&mut tx, caller, meta, TEMPLATE_UPDATED, id).await?;
    let template = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(template)
}

/// Archives a template (existing tasks keep it). Idempotent. Audited.
pub async fn archive(
    module: &Tasks,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<TaskTemplate, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_MANAGE).await?;
    let current = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if current.archived_at.is_none() {
        sqlx::query(
            "UPDATE task_templates SET archived_at = now(), version = version + 1 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("archive task template"))?;
        audit_template(&mut tx, caller, meta, TEMPLATE_ARCHIVED, id).await?;
    }
    let template = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(template)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_come_from_the_fixed_list() {
        assert!(placeholders_ok("تجهيز مكتب {employee} {date}"));
        assert!(placeholders_ok("no placeholder"));
        assert!(!placeholders_ok("{salary} of {employee}"));
        assert!(!placeholders_ok("open { brace"));
    }

    #[test]
    fn render_fills_and_falls_back() {
        assert_eq!(
            render("صرف سلفة {employee}", Some("فهد"), None, None),
            "صرف سلفة فهد"
        );
        assert_eq!(render("{employee}", None, None, None), "{employee}");
        assert_eq!(
            render("Letter {record_number}", None, Some("L-1"), None),
            "Letter L-1"
        );
    }

    #[test]
    fn seeds_are_valid() {
        for (code, name_ar, name_en, pattern, due, checklist) in SEEDS {
            assert!(code.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
            assert!(!name_ar.is_empty() && !name_en.is_empty());
            assert!(placeholders_ok(pattern) && pattern.chars().count() >= TITLE_MIN);
            assert!((0..=365).contains(&due));
            assert!(checklist.len() <= 50);
        }
    }
}
