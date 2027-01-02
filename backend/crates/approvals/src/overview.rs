//! Every request of the company the reader may see (card T-0206): whom it is about, its type and state,
//! whom it waits for and since when. For "where is my request?".
//!
//! - Needs `approvals.request.read`. A row is shown exactly when that right covers the person the
//!   request is about, the rule by which [`crate::requests::get`] opens it for a reader who is no
//!   party to it. The total, the search and the file go through the same condition
//!   ([`overview_rows`]), so none of them tells of a request out of reach.
//! - A row carries no facts and no answers: amounts and free text are read on the request itself.

use access::{Caller, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, PageInfo, PageRequest, Timestamp};
use serde::Serialize;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::counts::RequestStatusCounts;
use crate::engine::{self, request_columns};
use crate::remind::may_remind;
use crate::requests::{ApprovalRequest, RequestStatus, to_api};
use crate::{
    Approvals, REQUEST_READ, cursor, day_start, field_error, query_failed, require_module_access,
    saudi_date,
};

/// The list taken away as a file, in the audit log.
pub const REQUESTS_EXPORTED: Action = Action::new("approvals.request.export");

const Q_MAX: usize = 100;

/// The rows the reader may see, filtered: `$1` tenant, `$2` the subjects in reach (null = the whole
/// company), `$3` type code, `$4` status, `$5` late only, `$6` now, `$7` sent from, `$8` sent before,
/// `$9` the subjects whose name matches, `$10` the kinds their subject is not told of, `$11` the reader and `$12` his own
/// subject: he finds none of those about himself (T-0299), nor a single request he must not know of yet (T-0327).
macro_rules! overview_rows {
    () => {
        " FROM approval_requests r JOIN approval_request_types t \
            ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
          WHERE r.tenant_id = $1 AND ($2::uuid[] IS NULL OR r.subject_ref = ANY($2)) \
            AND ($3::text IS NULL OR t.code = $3) AND ($4::text IS NULL OR r.status = $4) \
            AND (NOT $5::boolean OR (r.status = 'IN_APPROVAL' AND r.step_due_at < $6::timestamptz)) \
            AND ($7::timestamptz IS NULL OR r.submitted_at >= $7) \
            AND ($8::timestamptz IS NULL OR r.submitted_at < $8) \
            AND ($9::uuid[] IS NULL OR r.subject_ref = ANY($9)) \
            AND NOT ((t.code = ANY($10) OR r.subject_untold) AND (r.subject_membership_id IS NOT DISTINCT FROM $11 \
                                            OR r.subject_ref IS NOT DISTINCT FROM $12))"
    };
}

/// What the reader looks for; everything unset = every request in reach.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverviewFilter {
    /// Part of the name or the employee code of the person the request is about.
    pub q: Option<String>,
    pub request_type_code: Option<String>,
    pub status: Option<RequestStatus>,
    /// Only requests whose approver is past the time limit.
    pub overdue: bool,
    /// Sent on or after this day (Saudi time).
    pub from: Option<CivilDate>,
    /// Sent on or before this day (Saudi time).
    pub to: Option<CivilDate>,
}

/// One request of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestOverviewItem {
    pub id: Uuid,
    pub request_type_code: String,
    pub request_type_name_ar: String,
    pub request_type_name_en: String,
    /// The employee the request is about. Null for a payroll run (it is about nobody: show who sent it)
    /// and when the subject is not an employee.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub subject: Option<EmployeeRef>,
    /// Who sent it; null when he has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requester: Option<EmployeeRef>,
    pub status: RequestStatus,
    pub submitted_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// The active step (1-based) while IN_APPROVAL, of `step_count`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current_step: Option<i32>,
    pub step_count: i32,
    /// The person it waits for; null when it waits for a role, for nobody, or he has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee_membership_id: Option<Uuid>,
    /// The role it waits for, with its name.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee_role_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee_role_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee_role_name_en: Option<String>,
    /// Since when it waits for this person or role; null when it waits for nobody.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waiting_since: Option<Timestamp>,
    /// The time limit of this step; null without one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub step_due_at: Option<Timestamp>,
    /// It still waits and the time limit has passed.
    pub overdue: bool,
    /// When the approver was last reminded; null = never (T-0206).
    #[serde(default)]
    pub last_reminded_at: Option<Timestamp>,
    /// You may remind him now: it waits for somebody else and no reminder went out today.
    #[serde(default)]
    pub can_remind: bool,
    /// As on the request: it was approved and taken back afterwards. Left out otherwise (T-0230).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_back_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestOverviewPage {
    /// Newest first.
    pub items: Vec<RequestOverviewItem>,
    /// How many requests fit the filter, all pages together: only those the reader may see.
    pub total: i64,
    pub page: PageInfo,
}

/// The requests in the reader's reach that fit `filter`, newest first. 403 without
/// `approvals.request.read`; 400 `q` TOO_LONG, `from` AFTER_TO.
pub async fn list(
    engine: &Approvals,
    caller: &Caller<'_>,
    filter: &OverviewFilter,
    page: &PageRequest,
) -> Result<RequestOverviewPage, AppError> {
    let after = page.cursor.as_deref().map(cursor::decode).transpose()?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let search = open(engine, &mut tx, caller, filter).await?;
    let total = search.count(&mut tx).await?;
    let mut found = search
        .rows(engine, &mut tx, after, i64::from(page.limit) + 1)
        .await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let has_more = found.len() > limit;
    found.truncate(limit);
    let last = found.last().map(|row| (row.created_at, row.request.id));
    let items = finish(engine, &mut tx, caller, found).await?;
    tx.commit().await?;
    Ok(RequestOverviewPage {
        items,
        total,
        page: cursor::page_info(has_more, last)?,
    })
}

/// How many requests of [`list`] are in each state under `filter`, its `status` left aside. The same errors.
pub async fn counts(
    engine: &Approvals,
    caller: &Caller<'_>,
    filter: &OverviewFilter,
) -> Result<RequestStatusCounts, AppError> {
    let filter = OverviewFilter {
        status: None,
        ..filter.clone()
    };
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let search = open(engine, &mut tx, caller, &filter).await?;
    let rows = search.count_by_status(&mut tx).await?;
    tx.commit().await?;
    RequestStatusCounts::of(rows)
}

/// [`list`] without pages, for a file: at most `max` rows, 400 `from` TOO_MANY_ROWS above it.
pub async fn export_rows(
    engine: &Approvals,
    caller: &Caller<'_>,
    filter: &OverviewFilter,
    max: i64,
) -> Result<Vec<RequestOverviewItem>, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let search = open(engine, &mut tx, caller, filter).await?;
    if search.count(&mut tx).await? > max {
        return Err(AppError::validation(vec![field_error(
            "from",
            "TOO_MANY_ROWS",
        )]));
    }
    let found = search.rows(engine, &mut tx, None, max).await?;
    let items = finish(engine, &mut tx, caller, found).await?;
    tx.commit().await?;
    Ok(items)
}

/// The audit event of a file with `row_count` requests. The searched name is not written.
pub async fn record_export(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &OverviewFilter,
    row_count: usize,
) -> Result<(), AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: REQUESTS_EXPORTED,
            entity_type: "approval_request",
            entity_id: None,
            before: None,
            after: Some(json!({
                "format": "XLSX",
                "request_type_code": filter.request_type_code,
                "status": filter.status,
                "overdue": filter.overdue,
                "from": filter.from,
                "to": filter.to,
                "searched": search_text(filter.q.as_deref())?.is_some(),
                "row_count": row_count,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// --- the query ------------------------------------------------------------------------------------

/// The filter after the permission check, as the statements bind it.
struct Search {
    reach: Option<Vec<Uuid>>,
    type_code: Option<String>,
    status: Option<&'static str>,
    overdue: bool,
    now: DateTime<Utc>,
    from: Option<DateTime<Utc>>,
    before: Option<DateTime<Utc>>,
    named: Option<Vec<Uuid>>,
    reader: Uuid,
    own: Option<Uuid>,
}

struct Found {
    request: ApprovalRequest,
    type_name_ar: String,
    type_name_en: String,
    step_count: usize,
    last_event_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// What was typed in a search field; `None` = nothing. 400 `q` TOO_LONG.
pub(crate) fn search_text(q: Option<&str>) -> Result<Option<&str>, AppError> {
    let text = q.map(str::trim).filter(|q| !q.is_empty());
    if text.is_some_and(|text| text.chars().count() > Q_MAX) {
        return Err(AppError::validation(vec![field_error("q", "TOO_LONG")]));
    }
    Ok(text)
}

async fn open(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    filter: &OverviewFilter,
) -> Result<Search, AppError> {
    require_module_access(tx, caller).await?;
    let grants = caller.grants(tx, REQUEST_READ).await?;
    let text = search_text(filter.q.as_deref())?;
    if filter
        .from
        .zip(filter.to)
        .is_some_and(|(from, to)| from > to)
    {
        return Err(AppError::validation(vec![field_error("from", "AFTER_TO")]));
    }
    let reach = if grants.has_all() {
        None
    } else {
        // Asked per person with the rule of `get` itself, so the list and the request cannot differ.
        let refs: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT subject_ref FROM approval_requests WHERE tenant_id = $1",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("list request subjects"))?;
        let subjects = engine.org.subjects(tx, &refs).await?;
        Some(
            subjects
                .into_iter()
                .filter(|(_, subject)| {
                    grants.covers(&caller.principal, &Target::Subject(subject.clone()))
                })
                .map(|(reference, _)| reference)
                .collect(),
        )
    };
    let named = match text {
        Some(text) => Some(engine.org.matching(tx, text).await?),
        None => None,
    };
    let reader = caller.principal.membership_id;
    let own = engine.org.subject_of_membership(tx, reader).await?;
    Ok(Search {
        reader,
        own,
        reach,
        type_code: filter.request_type_code.clone(),
        status: filter.status.map(RequestStatus::db_value),
        overdue: filter.overdue,
        now: engine.now(),
        from: filter.from.map(|day| day_start(day.as_naive())),
        before: filter
            .to
            .and_then(|day| day.as_naive().checked_add_days(Days::new(1)))
            .map(day_start),
        named,
    })
}

impl Search {
    async fn count(&self, tx: &mut TenantTx) -> Result<i64, AppError> {
        sqlx::query_scalar(concat!("SELECT count(*)", overview_rows!()))
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(&self.reach)
            .bind(&self.type_code)
            .bind(self.status)
            .bind(self.overdue)
            .bind(self.now)
            .bind(self.from)
            .bind(self.before)
            .bind(&self.named)
            .bind(crate::kinds::untold_codes())
            .bind(self.reader)
            .bind(self.own)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("count all requests"))
    }

    async fn count_by_status(&self, tx: &mut TenantTx) -> Result<Vec<(String, i64)>, AppError> {
        sqlx::query_as(concat!(
            "SELECT r.status, count(*)",
            overview_rows!(),
            " GROUP BY r.status"
        ))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&self.reach)
        .bind(&self.type_code)
        .bind(self.status)
        .bind(self.overdue)
        .bind(self.now)
        .bind(self.from)
        .bind(self.before)
        .bind(&self.named)
        .bind(crate::kinds::untold_codes())
        .bind(self.reader)
        .bind(self.own)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("count all requests by state"))
    }

    async fn rows(
        &self,
        engine: &Approvals,
        tx: &mut TenantTx,
        after: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
    ) -> Result<Vec<Found>, AppError> {
        let (after_at, after_id) = after.unzip();
        // Every change of the approver writes a history row, so the last one is when the wait began. A
        // reminder changes no approver.
        let rows = sqlx::query(concat!(
            "SELECT ",
            request_columns!(),
            ", t.name_ar, t.name_en, (SELECT max(h.occurred_at) FROM approval_history h \
                 WHERE h.tenant_id = r.tenant_id AND h.request_id = r.id AND h.event <> 'REMIND') AS last_event_at",
            overview_rows!(),
            " AND ($13::timestamptz IS NULL OR (r.created_at, r.id) < ($13, $14)) \
              ORDER BY r.created_at DESC, r.id DESC LIMIT $15"
        ))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&self.reach)
        .bind(&self.type_code)
        .bind(self.status)
        .bind(self.overdue)
        .bind(self.now)
        .bind(self.from)
        .bind(self.before)
        .bind(&self.named)
        .bind(crate::kinds::untold_codes())
        .bind(self.reader)
        .bind(self.own)
        .bind(after_at)
        .bind(after_id)
        .bind(limit)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("list all requests"))?;
        let mut found = Vec::with_capacity(rows.len());
        for row in &rows {
            let request = engine::to_row(row)?;
            let read = || -> Result<Found, sqlx::Error> {
                Ok(Found {
                    type_name_ar: row.try_get("name_ar")?,
                    type_name_en: row.try_get("name_en")?,
                    step_count: request.steps.len(),
                    last_event_at: row.try_get("last_event_at")?,
                    created_at: request.created_at,
                    request: to_api(&request),
                })
            };
            found.push(read().map_err(query_failed("read listed request"))?);
        }
        let mut requests: Vec<ApprovalRequest> =
            found.iter().map(|row| row.request.clone()).collect();
        crate::names::fill(engine, tx, &mut requests, &mut []).await?;
        for (row, request) in found.iter_mut().zip(requests) {
            row.request = request;
        }
        Ok(found)
    }
}

/// The rows as the reader gets them, with the names of the roles they wait for.
async fn finish(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    found: Vec<Found>,
) -> Result<Vec<RequestOverviewItem>, AppError> {
    let now = engine.now();
    let roles = if found
        .iter()
        .any(|row| row.request.assignee_role_code.is_some())
    {
        access::pools::all(tx).await?
    } else {
        Vec::new()
    };
    let ids: Vec<Uuid> = found.iter().map(|row| row.request.id).collect();
    let reminded = crate::remind::last_sent(tx, &ids).await?;
    let (me, today) = (caller.principal.membership_id, saudi_date(now));
    Ok(found
        .into_iter()
        .map(|row| {
            let request = row.request;
            let waits = request.status == RequestStatus::InApproval;
            let last = reminded.get(&request.id).copied();
            let role = roles
                .iter()
                .find(|role| Some(&role.code) == request.assignee_role_code.as_ref());
            RequestOverviewItem {
                id: request.id,
                request_type_name_ar: row.type_name_ar,
                request_type_name_en: row.type_name_en,
                // Its subject is only the person who sent it (T-0191).
                subject: request
                    .subject
                    .filter(|_| !crate::requests::about_a_month(&request.request_type_code)),
                request_type_code: request.request_type_code,
                requester: request.requester,
                status: request.status,
                submitted_at: request.submitted_at,
                decided_at: request.decided_at,
                taken_back_at: request.taken_back_at,
                current_step: request.current_step,
                step_count: i32::try_from(row.step_count).unwrap_or(i32::MAX),
                assignee: request.assignee,
                assignee_membership_id: request.assignee_membership_id,
                assignee_role_name_ar: role.map(|role| role.name_ar.clone()),
                assignee_role_name_en: role.map(|role| role.name_en.clone()),
                assignee_role_code: request.assignee_role_code,
                waiting_since: waits.then(|| {
                    row.last_event_at
                        .map_or(request.submitted_at, Timestamp::from)
                }),
                overdue: waits
                    && request
                        .step_due_at
                        .is_some_and(|due| due.as_datetime() < now),
                step_due_at: request.step_due_at,
                last_reminded_at: last.map(Timestamp::from),
                can_remind: may_remind(waits, request.assignee_membership_id, last, me, today),
            }
        })
        .collect())
}
