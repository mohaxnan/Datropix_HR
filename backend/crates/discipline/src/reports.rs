//! What a manager reported about somebody (T-0299): who, when and what, sent for approval. It is no violation: nothing counts,
//! nothing is charged and the person it is about hears nothing of it, here and in the approvals (kind `violation_report`,
//! `subject_told: false`), whatever his rights.
//!
//! Approved, the worker records the violation in the name of who reported it ([`close`], called by [`crate::decision`]): he
//! is the recorder everywhere, so he never answers the objection to it. The employee is charged then and has his days to
//! answer (Labour Law Art. 71); the penalty goes through its own request `discipline_penalty`. The 30 days of Art. 69 count
//! from the day of the report, and [`check_approval`] refuses an approval after them.
//!
//! Returned, who sent it changes it here and sends it again through the approvals.

use access::{Caller, Principal, Target};
use approvals::config::BuiltinType;
use approvals::requests::{RequestStatus, SubmitInput};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, PageInfo, PageRequest, Timestamp, UserId};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::severities::{self, ViolationSeverity};
use crate::types::find;
use crate::violations::{
    DISCOVERY_WINDOW_DAYS, Facts, MAX_FILES, MAX_NOTES, NewCase, active_rule, decode_cursor,
    forbid_own_record, open_case, time_of,
};
use crate::{
    Discipline, MODULE, VIOLATION_RECORD, VIOLATION_REPORT, conflict, ensure_setup, field_error,
    holds_on, invalid, query_failed, require_on_employee,
};

/// The approvals request type of a report.
pub const APPROVAL_TYPE_CODE: &str = "violation_report";
pub const REPORT_CREATED: Action = Action::new("discipline.report.create");
pub const REPORT_UPDATED: Action = Action::new("discipline.report.update");
pub const REPORT_DECIDED: Action = Action::new("discipline.report.decide");
/// 409 detail codes (field `request_id`) of an approval that comes too late for what was reported.
pub const RULE_INACTIVE: &str = "REPORT_RULE_INACTIVE";
pub const EMPLOYEE_INACTIVE: &str = "REPORT_EMPLOYEE_INACTIVE";
pub const OVER_30_DAYS: &str = "REPORTED_OVER_30_DAYS_AGO";

/// The built-in type: the path of a penalty (the employee's manager, then HR). Who reported is never a step of it.
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "بلاغ عن مخالفة",
        name_en: "Violation report",
        default_steps: crate::approval_type().default_steps,
    }
}

/// PENDING: waits in its approval path, or returned to who sent it. APPROVED: it became a violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViolationReportStatus {
    Pending,
    Approved,
    Rejected,
    Cancelled,
}

impl ViolationReportStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            ViolationReportStatus::Pending => "PENDING",
            ViolationReportStatus::Approved => "APPROVED",
            ViolationReportStatus::Rejected => "REJECTED",
            ViolationReportStatus::Cancelled => "CANCELLED",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            ViolationReportStatus::Pending,
            ViolationReportStatus::Approved,
            ViolationReportStatus::Rejected,
            ViolationReportStatus::Cancelled,
        ]
        .into_iter()
        .find(|one| one.db_value() == value)
    }
}

/// Report a violation of someone in the team.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationReportInput {
    pub employee_id: Uuid,
    pub violation_code: String,
    pub occurred_on: CivilDate,
    #[cfg_attr(
        feature = "openapi",
        schema(pattern = r"^([01][0-9]|2[0-3]):[0-5][0-9]$")
    )]
    pub occurred_time: Option<String>,
    pub severity: Option<ViolationSeverity>,
    pub description: Option<String>,
    pub attachment_file_ids: Option<Vec<Uuid>>,
}

/// What a returned report says from now on (full replacement).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationReportUpdate {
    pub occurred_on: CivilDate,
    #[cfg_attr(
        feature = "openapi",
        schema(pattern = r"^([01][0-9]|2[0-3]):[0-5][0-9]$")
    )]
    pub occurred_time: Option<String>,
    pub description: Option<String>,
}

/// A report of a violation that waits for approval before it is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationReport {
    pub id: Uuid,
    pub number: i64,
    pub employee: EmployeeRef,
    pub violation_code: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub category: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub severity: Option<ViolationSeverity>,
    /// Its name, for who reads the report and has no right to the list of severities (T-0327).
    pub severity_name_ar: Option<String>,
    pub severity_name_en: Option<String>,
    pub occurred_on: CivilDate,
    #[cfg_attr(
        feature = "openapi",
        schema(required = true, pattern = r"^([01][0-9]|2[0-3]):[0-5][0-9]$")
    )]
    pub occurred_time: Option<String>,
    pub description: String,
    pub status: ViolationReportStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reported_by: Option<EmployeeRef>,
    pub created_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_number: Option<i64>,
    pub attachment_count: i64,
    pub can_edit: bool,
}

/// One page of reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationReportPage {
    pub items: Vec<ViolationReport>,
    pub page: PageInfo,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ViolationReportFilter {
    pub status: Option<ViolationReportStatus>,
    pub employee_id: Option<Uuid>,
    /// Only those the caller sent.
    pub mine: bool,
}

/// One row, before its names are known.
pub(crate) struct Report {
    id: Uuid,
    number: i64,
    pub(crate) employee_id: Uuid,
    violation_code: String,
    severity: Option<ViolationSeverity>,
    occurred_on: NaiveDate,
    occurred_time: Option<NaiveTime>,
    reported_on: NaiveDate,
    description: String,
    pub(crate) reporter: Uuid,
    pub(crate) status: ViolationReportStatus,
    pub(crate) approval: Option<Uuid>,
    created_at: DateTime<Utc>,
    decided_at: Option<DateTime<Utc>>,
    pub(crate) violation_id: Option<Uuid>,
    violation_number: Option<i64>,
    name_ar: Option<String>,
    name_en: Option<String>,
    category: Option<String>,
    severity_names: (Option<String>, Option<String>),
}

macro_rules! report_select {
    () => {
        "SELECT p.id, p.number, p.employee_id, p.violation_code, p.severity, p.occurred_on, p.occurred_time, p.reported_on, \
         p.description, p.reported_by_membership_id, p.status, p.approval_request_id, p.created_at, p.decided_at, \
         p.violation_id, v.number AS violation_number, t.name_ar, t.name_en, t.category, \
         s.name_ar AS severity_name_ar, s.name_en AS severity_name_en \
         FROM discipline_reports p \
         LEFT JOIN discipline_severities s ON s.tenant_id = p.tenant_id AND s.code = p.severity \
         LEFT JOIN discipline_violations v ON v.tenant_id = p.tenant_id AND v.id = p.violation_id \
         LEFT JOIN discipline_violation_types t ON t.tenant_id = p.tenant_id AND t.code = p.violation_code \
         WHERE p.tenant_id = $1"
    };
}

fn to_report(row: &sqlx::postgres::PgRow) -> Result<Report, sqlx::Error> {
    let status: String = row.try_get("status")?;
    Ok(Report {
        id: row.try_get("id")?,
        number: row.try_get("number")?,
        employee_id: row.try_get("employee_id")?,
        violation_code: row.try_get("violation_code")?,
        severity: ViolationSeverity::from_row(row)?,
        occurred_on: row.try_get("occurred_on")?,
        occurred_time: row.try_get("occurred_time")?,
        reported_on: row.try_get("reported_on")?,
        description: row.try_get("description")?,
        reporter: row.try_get("reported_by_membership_id")?,
        status: ViolationReportStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown report status".into()))?,
        approval: row.try_get("approval_request_id")?,
        created_at: row.try_get("created_at")?,
        decided_at: row.try_get("decided_at")?,
        violation_id: row.try_get("violation_id")?,
        violation_number: row.try_get("violation_number")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        category: row.try_get("category")?,
        severity_names: (
            row.try_get("severity_name_ar")?,
            row.try_get("severity_name_en")?,
        ),
    })
}

/// Report `id`, no right checked. `lock`: its row, for the rest of the transaction.
pub(crate) async fn by_id(
    tx: &mut TenantTx,
    id: Uuid,
    lock: bool,
) -> Result<Option<Report>, AppError> {
    let query = if lock {
        sqlx::query(concat!(report_select!(), " AND p.id = $2 FOR UPDATE OF p"))
    } else {
        sqlx::query(concat!(report_select!(), " AND p.id = $2"))
    };
    query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find report"))?
        .as_ref()
        .map(to_report)
        .transpose()
        .map_err(query_failed("decode report"))
}

/// May `caller` read `report`? Who sent it, the steps of its path and those who may record on the employee; never himself.
pub(crate) async fn reads(
    engine: &approvals::Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    report: &Report,
) -> Result<bool, AppError> {
    let me = caller.principal.membership_id;
    if people::directory::employee_of_membership(tx, me).await? == Some(report.employee_id) {
        return Ok(false);
    }
    if report.reporter == me || holds_on(tx, caller, VIOLATION_RECORD, report.employee_id).await? {
        return Ok(true);
    }
    match report.approval {
        Some(request) => {
            approvals::requests::is_in_path(engine, tx, &caller.principal, request).await
        }
        None => Ok(false),
    }
}

/// The date and the text of a report made on `reported_on`, checked.
fn check(
    occurred_on: NaiveDate,
    reported_on: NaiveDate,
    hired_on: NaiveDate,
    description: &str,
    problems: &mut Vec<kernel::FieldError>,
) {
    if occurred_on > reported_on {
        problems.push(field_error("occurred_on", "IN_THE_FUTURE"));
    } else if occurred_on < reported_on - Duration::days(DISCOVERY_WINDOW_DAYS) {
        problems.push(field_error("occurred_on", "TOO_FAR_BACK"));
    }
    if occurred_on < hired_on {
        problems.push(field_error("occurred_on", "BEFORE_HIRE_DATE"));
    }
    if description.chars().count() > MAX_NOTES {
        problems.push(field_error("description", "TOO_LONG"));
    }
}

/// Needs `discipline.violation.report` on the employee, never about oneself (400 `employee_id` OWN_VIOLATION_RECORD). Writes the
/// report and sends it for approval in one transaction. Audited without the text.
pub async fn create(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ViolationReportInput,
) -> Result<ViolationReport, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee =
        require_on_employee(&mut tx, caller, VIOLATION_REPORT, input.employee_id).await?;
    forbid_own_record(&mut tx, caller, input.employee_id).await?;
    let today = module.today();
    let description = input.description.as_deref().unwrap_or("").trim();
    let occurred_on = input.occurred_on.as_naive();
    let mut problems = Vec::new();
    check(
        occurred_on,
        today,
        employee.hire_date,
        description,
        &mut problems,
    );
    if !employee.active {
        problems.push(field_error("employee_id", "INACTIVE"));
    }
    let time = time_of(input.occurred_time.as_deref()).unwrap_or_else(|problem| {
        problems.push(problem);
        None
    });
    let files = input.attachment_file_ids.as_deref().unwrap_or_default();
    if files.len() > MAX_FILES {
        problems.push(field_error("attachment_file_ids", "TOO_MANY"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    let rule = active_rule(module, &mut tx, &input.violation_code, employee.id).await?;
    if rule.attachments_required && files.is_empty() {
        return Err(invalid("attachment_file_ids", "REQUIRED"));
    }
    if rule.reason_required && description.is_empty() {
        return Err(invalid("description", "REQUIRED"));
    }
    severities::check(&mut tx, input.severity.as_ref(), rule.severity.as_ref()).await?;
    let severity = input.severity.as_ref().or(rule.severity.as_ref());
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO discipline_reports (tenant_id, employee_id, violation_code, severity, occurred_on, occurred_time, \
         reported_on, description, reported_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(tenant)
    .bind(employee.id)
    .bind(&rule.code)
    .bind(severity.map(ViolationSeverity::as_str))
    .bind(occurred_on)
    .bind(time)
    .bind(today)
    .bind(description)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert report"))?;
    crate::attachments::take(&mut tx, caller, meta, id, files).await?;
    let mut facts = json!({ "violation_code": rule.code });
    if let Some(severity) = severity {
        facts["severity"] = json!(severity);
    }
    let approval = approvals::requests::submit_in_allowed(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(employee.id),
            entity_ref: Some(id),
            facts: Some(facts),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE discipline_reports SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("link the request of a report"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: REPORT_CREATED,
            entity_type: "discipline_report",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee.id, "violation_code": rule.code, "severity": severity,
                "occurred_on": occurred_on, "approval_request_id": approval.id, "files": files.len(),
            })),
        },
    )
    .await?;
    let created = one(&mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `discipline.violation.report` or `discipline.violation.record` at any reach: what the caller sent, and what was
/// reported about the people he may record on. Newest first, never one about himself.
pub async fn list(
    module: &Discipline,
    caller: &Caller<'_>,
    filter: ViolationReportFilter,
    page: &PageRequest,
) -> Result<ViolationReportPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let recorder = caller
        .access
        .grants(&mut tx, &caller.principal, VIOLATION_RECORD)
        .await?;
    if recorder.is_empty() {
        caller.grants(&mut tx, VIOLATION_REPORT).await?;
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let me = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(&mut tx, me).await?;
    let reach: Option<Vec<Uuid>> = if recorder.has_all() {
        None
    } else {
        let about: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT employee_id FROM discipline_reports WHERE tenant_id = $1",
        )
        .bind(tenant)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list employees with reports"))?;
        let subjects = people::directory::subjects_of(&mut tx, &about).await?;
        Some(
            subjects
                .into_iter()
                .filter(|(_, subject)| {
                    recorder.covers(&caller.principal, &Target::Subject(subject.clone()))
                })
                .map(|(id, _)| id)
                .collect(),
        )
    };
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        report_select!(),
        " AND (p.reported_by_membership_id = $2 OR (NOT $3 AND ($4::uuid[] IS NULL OR p.employee_id = ANY($4)))) \
          AND ($5::uuid IS NULL OR p.employee_id <> $5) AND ($6::uuid IS NULL OR p.employee_id = $6) \
          AND ($7::text IS NULL OR p.status = $7) \
          AND ($8::timestamptz IS NULL OR (p.created_at, p.id) < ($8, $9)) \
          ORDER BY p.created_at DESC, p.id DESC LIMIT $10"
    ))
    .bind(tenant)
    .bind(me)
    .bind(filter.mine)
    .bind(reach)
    .bind(own)
    .bind(filter.employee_id)
    .bind(filter.status.map(ViolationReportStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list reports"))?;
    let mut reports = rows
        .iter()
        .map(to_report)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode report"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = reports.len() > limit;
    reports.truncate(limit);
    let page = match reports.last().filter(|_| more) {
        Some(last) => PageInfo::more(format!(
            "{}_{}",
            last.created_at.timestamp_micros(),
            last.id.simple()
        ))
        .map_err(|_| AppError::internal())?,
        None => PageInfo::last(),
    };
    let items = shown(&mut tx, caller, reports).await?;
    tx.commit().await?;
    Ok(ViolationReportPage { items, page })
}

/// For who sent it, the steps of its path and those who may record on the employee; 404 for anyone else and for himself.
pub async fn get(
    module: &Discipline,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<ViolationReport, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let report = by_id(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    if !reads(&module.approvals, &mut tx, caller, &report).await? {
        return Err(AppError::not_found());
    }
    let found = one(&mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(found)
}

/// Only who sent it (403 for another reader, 404 for anybody else), while it is returned to him (409 `status`
/// NOT_RETURNED). Audited without the text.
pub async fn update(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ViolationReportUpdate,
) -> Result<ViolationReport, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let report = by_id(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    if !reads(&module.approvals, &mut tx, caller, &report).await? {
        return Err(AppError::not_found());
    }
    if report.reporter != caller.principal.membership_id {
        return Err(access::AccessDenied.into());
    }
    let report = lock_returned(&mut tx, &report)
        .await?
        .ok_or_else(|| conflict("This report is not returned.", "status", "NOT_RETURNED"))?;
    let employee = people::directory::employee_facts(&mut tx, report.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let description = input.description.as_deref().unwrap_or("").trim();
    // As its rule asks now; one that is gone asked for a reason.
    let asks = find(&mut tx, &report.violation_code)
        .await?
        .is_none_or(|rule| rule.reason_required);
    let occurred_on = input.occurred_on.as_naive();
    let mut problems = Vec::new();
    if asks && description.is_empty() {
        problems.push(field_error("description", "REQUIRED"));
    }
    check(
        occurred_on,
        report.reported_on,
        employee.hire_date,
        description,
        &mut problems,
    );
    let time = time_of(input.occurred_time.as_deref()).unwrap_or_else(|problem| {
        problems.push(problem);
        None
    });
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    sqlx::query(
        "UPDATE discipline_reports SET occurred_on = $3, occurred_time = $4, description = $5 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(occurred_on)
    .bind(time)
    .bind(description)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update report"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: REPORT_UPDATED,
            entity_type: "discipline_report",
            entity_id: Some(id),
            before: Some(json!({ "occurred_on": report.occurred_on })),
            after: Some(json!({
                "occurred_on": occurred_on, "text_changed": report.description != description,
            })),
        },
    )
    .await?;
    let updated = one(&mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(updated)
}

/// `report` again, locked with its request, when it is returned to who sent it; None otherwise.
pub(crate) async fn lock_returned(
    tx: &mut TenantTx,
    report: &Report,
) -> Result<Option<Report>, AppError> {
    let Some(request) = report.approval else {
        return Ok(None);
    };
    if !approvals::requests::lock_returned(tx, request).await? {
        return Ok(None);
    }
    Ok(by_id(tx, report.id, true)
        .await?
        .filter(|report| report.status == ViolationReportStatus::Pending))
}

async fn one(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<ViolationReport, AppError> {
    let report = by_id(tx, id, false).await?.ok_or_else(AppError::internal)?;
    shown(tx, caller, vec![report])
        .await?
        .pop()
        .ok_or_else(AppError::internal)
}

async fn shown(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    reports: Vec<Report>,
) -> Result<Vec<ViolationReport>, AppError> {
    let people: Vec<Uuid> = reports.iter().map(|report| report.employee_id).collect();
    let about: std::collections::HashMap<Uuid, EmployeeRef> =
        people::insights::employee_refs(tx, &people)
            .await?
            .into_iter()
            .map(|person| (person.id, person))
            .collect();
    let members: Vec<Uuid> = reports.iter().map(|report| report.reporter).collect();
    let reporters = people::insights::refs_by_employee_or_membership(tx, &members).await?;
    let ids: Vec<Uuid> = reports.iter().map(|report| report.id).collect();
    let files =
        files::lifecycle::count_of_records(tx, crate::attachments::OWNER_TYPE, &ids).await?;
    let mut out = Vec::with_capacity(reports.len());
    for report in reports {
        let his = report.reporter == caller.principal.membership_id
            && report.status == ViolationReportStatus::Pending;
        let can_edit = match report.approval.filter(|_| his) {
            Some(request) => {
                approvals::requests::status_of(tx, request).await? == Some(RequestStatus::Returned)
            }
            None => false,
        };
        out.push(ViolationReport {
            employee: about
                .get(&report.employee_id)
                .cloned()
                .ok_or_else(AppError::internal)?,
            reported_by: reporters.get(&report.reporter).cloned(),
            attachment_count: files.get(&report.id).map_or(0, |count| count.usable),
            id: report.id,
            number: report.number,
            violation_code: report.violation_code,
            violation_name_ar: report.name_ar,
            violation_name_en: report.name_en,
            category: report.category,
            severity: report.severity,
            severity_name_ar: report.severity_names.0,
            severity_name_en: report.severity_names.1,
            occurred_on: CivilDate::from_naive(report.occurred_on),
            occurred_time: report
                .occurred_time
                .map(|time| time.format("%H:%M").to_string()),
            description: report.description,
            status: report.status,
            approval_request_id: report.approval,
            created_at: Timestamp::from_datetime(report.created_at),
            decided_at: report.decided_at.map(Timestamp::from_datetime),
            violation_id: report.violation_id,
            violation_number: report.violation_number,
            can_edit,
        });
    }
    Ok(out)
}

// --- the decision ---------------------------------------------------------------------------------

/// May report `id` be approved on `today`? Called for every APPROVE of its request ([`crate::case::StatementWindowGuard`]).
pub(crate) async fn check_approval(
    tx: &mut TenantTx,
    id: Uuid,
    today: NaiveDate,
) -> Result<(), AppError> {
    let Some(report) = by_id(tx, id, false).await? else {
        return Ok(());
    };
    let refused = |message, code| Err(conflict(message, "request_id", code));
    if today > report.reported_on + Duration::days(DISCOVERY_WINDOW_DAYS) {
        return refused(
            "More than 30 days passed since the report (Labour Law Art. 69).",
            OVER_30_DAYS,
        );
    }
    if !find(tx, &report.violation_code)
        .await?
        .is_some_and(|rule| rule.active)
    {
        return refused("The rule of this report is no longer used.", RULE_INACTIVE);
    }
    if !people::directory::employee_facts(tx, report.employee_id)
        .await?
        .is_some_and(|employee| employee.active)
    {
        return refused("The employee is no longer active.", EMPLOYEE_INACTIVE);
    }
    Ok(())
}

/// Closes report `id` of `request` with the decision: APPROVED records the violation in the same transaction. False when
/// there is no such report that still waits. What may refuse was asked before the approval ([`check_approval`]).
pub(crate) async fn close(
    module: &Discipline,
    access: &dyn access::AccessControl,
    tx: &mut TenantTx,
    id: Uuid,
    request: Uuid,
    next: ViolationReportStatus,
) -> Result<bool, AppError> {
    let Some(report) = by_id(tx, id, true).await?.filter(|report| {
        report.approval == Some(request) && report.status == ViolationReportStatus::Pending
    }) else {
        return Ok(false);
    };
    let violation = if next == ViolationReportStatus::Approved {
        Some(become_violation(module, access, tx, &report).await?)
    } else {
        None
    };
    sqlx::query(
        "UPDATE discipline_reports SET status = $3, decided_at = now(), violation_id = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(next.db_value())
    .bind(violation)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("close report"))?;
    audit::record_decision(
        tx,
        REPORT_DECIDED,
        ("discipline_report", id),
        report.status.db_value(),
        next.db_value(),
    )
    .await?;
    Ok(true)
}

async fn become_violation(
    module: &Discipline,
    access: &dyn access::AccessControl,
    tx: &mut TenantTx,
    report: &Report,
) -> Result<Uuid, AppError> {
    let employee = people::directory::employee_facts(tx, report.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let rule = find(tx, &report.violation_code)
        .await?
        .ok_or_else(AppError::internal)?;
    let user: Uuid =
        sqlx::query_scalar("SELECT user_id FROM user_memberships WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(report.reporter)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("find who reported"))?;
    let reporter = Caller {
        principal: Principal {
            tenant: tx.tenant(),
            user_id: UserId::from_uuid(user),
            membership_id: report.reporter,
        },
        access,
    };
    let new = NewCase {
        employee: &employee,
        rule: &rule,
        facts: Facts {
            occurred_on: report.occurred_on,
            discovered_on: report.reported_on,
            notes: Some(report.description.clone()),
        },
        severity: report.severity.clone(),
        time: report.occurred_time,
        shared: false,
        reported: true,
    };
    let meta = RequestMeta::default();
    let opened = open_case(module, tx, &reporter, &meta, &new).await?;
    crate::case::charge(tx, &opened, &employee).await?;
    Ok(opened.id)
}
