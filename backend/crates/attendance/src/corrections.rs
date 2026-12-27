//! Attendance corrections: an employee (or HR for him) asks to set one day's check-in and/or
//! check-out. Submit writes the correction AND its approvals request (type
//! `attendance_correction`, subject = the employee, entity = the correction) in ONE transaction;
//! the decision comes back through [`crate::decision`]. An APPROVED correction replaces that side of
//! the day's punches when the day is computed (punches themselves never change).

use access::Caller;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::zones::{LocationZones, may_be_on_work_date};
use crate::{
    APPROVAL_TYPE_CODE, ATTENDANCE_READ, Attendance, CORRECTION_SUBMIT,
    CORRECTION_SUBMIT_ON_BEHALF, ensure_setup, field_error, invalid, query_failed,
    require_on_employee,
};

pub const CORRECTION_SUBMITTED: Action = Action::new("time.correction.submit");
const MAX_REASON: usize = 500;

macro_rules! correction_columns {
    () => {
        "id, employee_id, work_date, check_in_at, check_out_at, reason, status, approval_request_id, \
         requested_by_membership_id, decided_at, created_at"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CorrectionStatus {
    /// In approval (or returned to the requester for changes).
    Pending,
    Approved,
    Rejected,
    Cancelled,
}

impl CorrectionStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            CorrectionStatus::Pending => "PENDING",
            CorrectionStatus::Approved => "APPROVED",
            CorrectionStatus::Rejected => "REJECTED",
            CorrectionStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "PENDING" => Some(CorrectionStatus::Pending),
            "APPROVED" => Some(CorrectionStatus::Approved),
            "REJECTED" => Some(CorrectionStatus::Rejected),
            "CANCELLED" => Some(CorrectionStatus::Cancelled),
            _ => None,
        }
    }
}

/// A new correction.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CorrectionInput {
    /// The employee; omit for yourself (your user must be linked to an employee).
    pub employee_id: Option<Uuid>,
    /// The day to correct (not in the future).
    pub work_date: CivilDate,
    /// The real check-in (its Saudi date is the work date or the next day); at least one of the two.
    pub check_in_at: Option<Timestamp>,
    /// The real check-out (its Saudi date is the work date or the next day).
    pub check_out_at: Option<Timestamp>,
    /// 1–500 characters.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceCorrection {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out_at: Option<Timestamp>,
    pub reason: String,
    pub status: CorrectionStatus,
    /// The approvals request (decide / cancel / history at `/v1/approvals/requests/{id}`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requested_by_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceCorrectionPage {
    pub items: Vec<AttendanceCorrection>,
    pub page: PageInfo,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct CorrectionFilter {
    /// One employee (scope-checked); omit for the whole company (company-wide read) — without it,
    /// your own corrections.
    pub employee_id: Option<Uuid>,
    pub status: Option<CorrectionStatus>,
}

/// The punch-correction policy of the employee (T-0237): how many days after the work day a request can be sent
/// (400 `work_date` OUTSIDE_WINDOW) and how many requests of one work month may wait or be approved (409
/// `work_date` MONTHLY_CAP). Without a policy that covers him: no limit.
async fn check_policy(
    module: &Attendance,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    date: NaiveDate,
) -> Result<(), AppError> {
    let resolved = crate::policies::punch_correction_for(tx, employee, date).await?;
    let Some(rules) = resolved.rules().copied() else {
        return Ok(());
    };
    if rules
        .submit_within_days
        .is_some_and(|window| (module.today() - date).num_days() > window)
    {
        return Err(invalid("work_date", "OUTSIDE_WINDOW"));
    }
    let Some(cap) = rules.monthly_requests else {
        return Ok(());
    };
    // Two requests of one employee are counted one after the other.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('time.correction:' || $1::text, 0))",
    )
    .bind(employee.id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock corrections of an employee"))?;
    let month = date.with_day(1).unwrap_or(date);
    let sent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM time_corrections WHERE tenant_id = $1 AND employee_id = $2 \
         AND date_trunc('month', work_date)::date = $3 AND status IN ('PENDING', 'APPROVED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(month)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count corrections of a month"))?;
    if sent >= cap {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "The punch-correction policy allows no more requests for this month."
                .to_owned(),
            details: vec![field_error("work_date", "MONTHLY_CAP")],
        });
    }
    Ok(())
}

/// Self: `time.correction.submit`; for another employee: `time.correction.submit_on_behalf` with
/// a scope covering him. The approvals permissions apply as well. 409 while another correction of
/// the same day is pending; the punch-correction policy may refuse it ([`check_policy`]). Audited.
pub async fn submit(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &CorrectionInput,
) -> Result<AttendanceCorrection, AppError> {
    let date = input.work_date.as_naive();
    let check_in = input.check_in_at.map(|t| t.as_datetime());
    let check_out = input.check_out_at.map(|t| t.as_datetime());
    let mut problems = Vec::new();
    if check_in.is_none() && check_out.is_none() {
        problems.push(field_error("check_in_at", "REQUIRED"));
    }
    if let (Some(start), Some(end)) = (check_in, check_out)
        && end <= start
    {
        problems.push(field_error("check_out_at", "BEFORE_CHECK_IN"));
    }
    let sides = [("check_in_at", check_in), ("check_out_at", check_out)];
    for (field, at) in sides {
        // In no time zone on the work date; the employee's own zone is asked below.
        if at.is_some_and(|at| !may_be_on_work_date(at, date)) {
            problems.push(field_error(field, "OUTSIDE_WORK_DATE"));
        }
        if at.is_some_and(|at| at > module.now()) {
            problems.push(field_error(field, "IN_THE_FUTURE"));
        }
    }
    let reason = input.reason.trim();
    if !(1..=MAX_REASON).contains(&reason.chars().count()) {
        problems.push(field_error("reason", "INVALID_VALUE"));
    }
    // Tomorrow in Saudi Arabia may already be today in a zone east of it: asked again below.
    if date > module.today() + Duration::days(1) {
        problems.push(field_error("work_date", "IN_THE_FUTURE"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }

    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, input.employee_id).await?;
    let zones = LocationZones::of(&mut tx, &[employee.id]).await?;
    let mut outside: Vec<_> = sides
        .into_iter()
        .filter(|(_, at)| at.is_some_and(|at| !zones.on_work_date(employee.id, at, date)))
        .map(|(field, _)| field_error(field, "OUTSIDE_WORK_DATE"))
        .collect();
    if date > zones.local_date(employee.id, module.now()) {
        outside.push(field_error("work_date", "IN_THE_FUTURE"));
    }
    if !outside.is_empty() {
        return Err(AppError::validation(outside));
    }
    if date < employee.hire_date || employee.end_date.is_some_and(|end| date > end) {
        return Err(invalid("work_date", "OUTSIDE_EMPLOYMENT"));
    }
    ensure_setup(&mut tx).await?;
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_corrections WHERE tenant_id = $1 AND employee_id = $2 \
         AND work_date = $3 AND status = 'PENDING')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(date)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check pending correction"))?;
    if pending {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "A correction of this day is already waiting for approval.".to_owned(),
            details: vec![field_error("work_date", "PENDING_EXISTS")],
        });
    }
    check_policy(module, &mut tx, &employee, date).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, check_out_at, reason, \
         requested_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(date)
    .bind(check_in)
    .bind(check_out)
    .bind(reason)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert correction"))?;
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(employee.id),
            entity_ref: Some(id),
            facts: Some(json!({ "work_date": input.work_date.to_string() })),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE time_corrections SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("link approval request"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: CORRECTION_SUBMITTED,
            entity_type: "time_correction",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee.id, "work_date": input.work_date,
                "check_in_at": input.check_in_at, "check_out_at": input.check_out_at,
                "approval_request_id": approval.id,
            })),
        },
    )
    .await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

pub(crate) async fn resolve_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<EmployeeFacts, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    match employee_id {
        Some(id) if Some(id) != own => {
            require_on_employee(tx, caller, CORRECTION_SUBMIT_ON_BEHALF, id).await
        }
        _ => {
            caller.grants(tx, CORRECTION_SUBMIT).await?;
            let own = own.ok_or_else(|| invalid("employee_id", "NOT_LINKED"))?;
            people::directory::employee_facts(tx, own)
                .await?
                .ok_or_else(AppError::internal)
        }
    }
}

/// Needs `time.attendance.read` covering the employee. 404 for an unknown id.
pub async fn get(
    module: &Attendance,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<AttendanceCorrection, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let correction = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, ATTENDANCE_READ, correction.employee_id).await?;
    tx.commit().await?;
    Ok(correction)
}

/// Needs `time.attendance.read`: on the employee when filtered; company-wide grant for the whole
/// company; otherwise the caller's own corrections. Newest work date first.
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
    filter: CorrectionFilter,
    page: &PageRequest,
) -> Result<AttendanceCorrectionPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let employee = match filter.employee_id {
        Some(id) => Some(
            require_on_employee(&mut tx, caller, ATTENDANCE_READ, id)
                .await?
                .id,
        ),
        None if grants.has_all() => None,
        None => {
            match people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
                .await?
            {
                Some(own) => Some(own),
                None => {
                    tx.commit().await?;
                    return Ok(AttendanceCorrectionPage {
                        items: Vec::new(),
                        page: PageInfo::last(),
                    });
                }
            }
        }
    };
    let (after_date, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        correction_columns!(),
        " FROM time_corrections WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR employee_id = $2) AND ($3::text IS NULL OR status = $3) \
           AND ($4::date IS NULL OR (work_date, id) < ($4, $5)) \
         ORDER BY work_date DESC, id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(filter.status.map(CorrectionStatus::db_value))
    .bind(after_date)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list corrections"))?;
    tx.commit().await?;
    let mut items = rows
        .iter()
        .map(to_correction)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read correction"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!("{}_{}", last.work_date, last.id.simple()))
                .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(AttendanceCorrectionPage { items, page })
}

/// A correction that waits for a decision (T-0202).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingCorrection {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub work_date: NaiveDate,
    pub approval_request_id: Option<Uuid>,
}

/// The corrections of `employees` for a day of `from..=to` that wait for a decision, oldest day first.
/// In the caller's transaction; no permission check.
pub async fn waiting(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<WaitingCorrection>, AppError> {
    let rows: Vec<(Uuid, Uuid, NaiveDate, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, employee_id, work_date, approval_request_id FROM time_corrections \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 AND status = 'PENDING' \
         ORDER BY employee_id, work_date, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read waiting corrections"))?;
    Ok(rows
        .into_iter()
        .map(
            |(id, employee_id, work_date, approval_request_id)| WaitingCorrection {
                id,
                employee_id,
                work_date,
                approval_request_id,
            },
        )
        .collect())
}

pub(crate) fn decode_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (date, id) = cursor.split_once('_').ok_or_else(bad)?;
    let date: CivilDate = date.parse().map_err(|_| bad())?;
    Ok((date.as_naive(), Uuid::try_parse(id).map_err(|_| bad())?))
}

pub(crate) async fn load(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<AttendanceCorrection>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        correction_columns!(),
        " FROM time_corrections WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find correction"))?;
    row.as_ref()
        .map(to_correction)
        .transpose()
        .map_err(query_failed("read correction"))
}

fn to_correction(row: &sqlx::postgres::PgRow) -> Result<AttendanceCorrection, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(format!("unknown {what}").into());
    let status: String = row.try_get("status")?;
    let date: NaiveDate = row.try_get("work_date")?;
    let check_in: Option<DateTime<Utc>> = row.try_get("check_in_at")?;
    let check_out: Option<DateTime<Utc>> = row.try_get("check_out_at")?;
    let decided_at: Option<DateTime<Utc>> = row.try_get("decided_at")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    Ok(AttendanceCorrection {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        work_date: CivilDate::from_naive(date),
        check_in_at: check_in.map(Timestamp::from_datetime),
        check_out_at: check_out.map(Timestamp::from_datetime),
        reason: row.try_get("reason")?,
        status: CorrectionStatus::from_db(&status).ok_or_else(|| decode("status"))?,
        approval_request_id: row.try_get("approval_request_id")?,
        requested_by_membership_id: row.try_get("requested_by_membership_id")?,
        decided_at: decided_at.map(Timestamp::from_datetime),
        created_at: Timestamp::from_datetime(created_at),
    })
}
