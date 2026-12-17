//! Custody requests of the employee himself (card T-0154 B2, spec 13 §10 C1 / C5, §14):
//!
//! - ISSUE: he asks for an item of a type. It goes through the approvals engine (type
//!   `custody_request`); once approved it waits for HR's hand-over, which completes it;
//! - RETURN: he asks to give an item back. Nothing is decided (spec D10), so it starts APPROVED and
//!   waits for the collection; the recorded return completes it.
//!
//! The custody officers are told when a request waits for them (CUSTODY_REQUEST_WAITING). The
//! employee's reason never enters the audit, an approval fact, a log or a notification.

use access::Caller;
use alerts::{EntityType, NotificationKind, NotificationParams};
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::assets::{AssetTypeRef, type_ref};
use crate::assignments::{AssignmentStatus, cursor_after, decode_cursor};
use crate::{
    APPROVAL_TYPE_CODE, ASSIGNMENT_MANAGE, ASSIGNMENT_READ, Custody, REQUEST_DECIDED_EVENT,
    REQUEST_SUBMIT, assignments, clean_text, conflict, ensure_setup, field_error, invalid, notices,
    own_employee, query_failed, require_on_employee, require_on_record, types,
};

pub const REQUEST_CREATED: Action = Action::new("custody.request.create");
pub const REQUEST_CANCELLED: Action = Action::new("custody.request.cancel");
const MAX_REASON: usize = 300;
/// A request may name a day at most this far ahead.
const MAX_AHEAD_DAYS: u64 = 366;

/// What the employee asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyRequestKind {
    /// An item of a type.
    Issue,
    /// To give back an item he holds.
    Return,
}

impl CustodyRequestKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            CustodyRequestKind::Issue => "ISSUE",
            CustodyRequestKind::Return => "RETURN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyRequestStatus {
    /// ISSUE: waits for the approvers.
    Pending,
    /// Waits for the hand-over (ISSUE) or the collection (RETURN).
    Approved,
    Rejected,
    Cancelled,
    /// The item was handed over / given back.
    Completed,
}

impl CustodyRequestStatus {
    pub const ALL: [CustodyRequestStatus; 5] = [
        CustodyRequestStatus::Pending,
        CustodyRequestStatus::Approved,
        CustodyRequestStatus::Rejected,
        CustodyRequestStatus::Cancelled,
        CustodyRequestStatus::Completed,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            CustodyRequestStatus::Pending => "PENDING",
            CustodyRequestStatus::Approved => "APPROVED",
            CustodyRequestStatus::Rejected => "REJECTED",
            CustodyRequestStatus::Cancelled => "CANCELLED",
            CustodyRequestStatus::Completed => "COMPLETED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.db_value() == value)
    }
}

/// A custody request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyRequest {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub kind: CustodyRequestKind,
    /// The type asked for, or the type of the item to give back.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub custody_type: Option<AssetTypeRef>,
    /// RETURN: the assignment to give back.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignment_id: Option<Uuid>,
    /// RETURN: the item.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub asset_code: Option<String>,
    /// RETURN: the item.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub asset_name: Option<String>,
    /// ISSUE: needed from; RETURN: the proposed day.
    pub wanted_on: CivilDate,
    /// ISSUE: when he expects to give it back (null = no planned return).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub expected_return_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    pub status: CustodyRequestStatus,
    /// ISSUE: the approval request that decides it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// Why HR closed the approved request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_reason: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyRequestPage {
    pub items: Vec<CustodyRequest>,
    pub page: PageInfo,
}

/// Ask for an item, or to give one back (for oneself).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyRequestInput {
    pub kind: CustodyRequestKind,
    /// ISSUE (required): an active type.
    pub type_id: Option<Uuid>,
    /// RETURN (required): an OPEN assignment of one's own.
    pub assignment_id: Option<Uuid>,
    /// Today or later, at most a year ahead.
    pub wanted_on: CivilDate,
    /// ISSUE only, on or after `wanted_on`.
    pub expected_return_on: Option<CivilDate>,
    /// Up to 300 characters.
    pub reason: Option<String>,
}

/// Close an approved request.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyRequestCloseInput {
    /// HR only: up to 300 characters. The employee reads it on his request.
    pub reason: Option<String>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct CustodyRequestFilter {
    pub employee_id: Option<Uuid>,
    pub kind: Option<CustodyRequestKind>,
    pub status: Option<CustodyRequestStatus>,
}

/// Needs `custody.request.submit` and an employee file of one's own (400 `employee_id` NOT_LINKED).
/// 400 for a missing / unknown / archived type or a bad date; 404 for an assignment that is not his;
/// 409 NOT_OPEN, `assignment_id` ALREADY_REQUESTED. Audited (no reason text).
pub async fn create(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &CustodyRequestInput,
) -> Result<CustodyRequest, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, REQUEST_SUBMIT).await?;
    let employee =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
            .await?
            .ok_or_else(|| invalid("employee_id", "NOT_LINKED"))?;
    let reason = check_input(input, module.today())?;
    types::ensure_seeded(&mut tx).await?;
    let id = match input.kind {
        CustodyRequestKind::Issue => {
            issue(
                module,
                &mut tx,
                caller,
                meta,
                input,
                employee,
                reason.as_deref(),
            )
            .await?
        }
        CustodyRequestKind::Return => {
            give_back(module, &mut tx, caller, input, employee, reason.as_deref()).await?
        }
    };
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: REQUEST_CREATED,
            entity_type: "custody_request",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee, "kind": created.kind, "type_id": input.type_id,
                "assignment_id": created.assignment_id, "wanted_on": created.wanted_on,
                "expected_return_on": created.expected_return_on, "status": created.status,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Which fields go with which kind, and the dates. Returns the cleaned reason.
fn check_input(input: &CustodyRequestInput, today: NaiveDate) -> Result<Option<String>, AppError> {
    let mut problems = Vec::new();
    let (wanted, unwanted) = match input.kind {
        CustodyRequestKind::Issue => (
            ("type_id", input.type_id),
            ("assignment_id", input.assignment_id),
        ),
        CustodyRequestKind::Return => (
            ("assignment_id", input.assignment_id),
            ("type_id", input.type_id),
        ),
    };
    if wanted.1.is_none() {
        problems.push(field_error(wanted.0, "REQUIRED"));
    }
    if unwanted.1.is_some() {
        problems.push(field_error(unwanted.0, "NOT_ALLOWED"));
    }
    let wanted_on = input.wanted_on.as_naive();
    let latest = today
        .checked_add_days(Days::new(MAX_AHEAD_DAYS))
        .unwrap_or(today);
    if wanted_on < today {
        problems.push(field_error("wanted_on", "IN_THE_PAST"));
    } else if wanted_on > latest {
        problems.push(field_error("wanted_on", "TOO_FAR_AHEAD"));
    }
    if let Some(expected) = input.expected_return_on {
        if input.kind == CustodyRequestKind::Return {
            problems.push(field_error("expected_return_on", "NOT_ALLOWED"));
        } else if expected.as_naive() < wanted_on {
            problems.push(field_error("expected_return_on", "BEFORE_WANTED_ON"));
        }
    }
    let reason = clean_text(input.reason.as_deref(), "reason", MAX_REASON, &mut problems);
    if problems.is_empty() {
        Ok(reason)
    } else {
        Err(AppError::validation(problems))
    }
}

async fn issue(
    module: &Custody,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &CustodyRequestInput,
    employee: Uuid,
    reason: Option<&str>,
) -> Result<Uuid, AppError> {
    let type_id = input
        .type_id
        .ok_or_else(|| invalid("type_id", "REQUIRED"))?;
    let wanted = types::usable(tx, type_id).await?;
    ensure_setup(tx).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, expected_return_on, reason, \
         requested_by_membership_id) VALUES ($1, $2, 'ISSUE', $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(type_id)
    .bind(input.wanted_on.as_naive())
    .bind(input.expected_return_on.map(|d| d.as_naive()))
    .bind(reason)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert custody request"))?;
    let approval = approvals::requests::submit_in(
        &module.approvals,
        tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(employee),
            entity_ref: Some(id),
            facts: Some(json!({
                "kind": input.kind.db_value(), "category": wanted.category.db_value(),
            })),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE custody_requests SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("link approval request"))?;
    Ok(id)
}

async fn give_back(
    module: &Custody,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    input: &CustodyRequestInput,
    employee: Uuid,
    reason: Option<&str>,
) -> Result<Uuid, AppError> {
    let assignment_id = input
        .assignment_id
        .ok_or_else(|| invalid("assignment_id", "REQUIRED"))?;
    // Someone else's item answers like an unknown one.
    let assignment = assignments::lock(tx, assignment_id, module.today()).await?;
    if assignment.employee_id != employee {
        return Err(AppError::not_found());
    }
    if assignment.status != AssignmentStatus::Open {
        return Err(conflict(
            "The assignment is already closed.",
            "status",
            "NOT_OPEN",
        ));
    }
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM custody_requests WHERE tenant_id = $1 AND assignment_id = $2 \
         AND status IN ('PENDING', 'APPROVED'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(assignment_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check return request"))?;
    if open {
        return Err(conflict(
            "The return of this item was already requested.",
            "assignment_id",
            "ALREADY_REQUESTED",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_requests (tenant_id, employee_id, kind, assignment_id, wanted_on, reason, status, \
         requested_by_membership_id, decided_at) VALUES ($1, $2, 'RETURN', $3, $4, $5, 'APPROVED', $6, now()) \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(assignment_id)
    .bind(input.wanted_on.as_naive())
    .bind(reason)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert custody request"))?;
    tell_officers(tx, id, employee, input.wanted_on).await?;
    Ok(id)
}

/// CUSTODY_REQUEST_WAITING: the request waits for the hand-over or the collection.
async fn tell_officers(
    tx: &mut TenantTx,
    id: Uuid,
    employee: Uuid,
    wanted_on: CivilDate,
) -> Result<(), AppError> {
    notices::to_custody_officers(
        tx,
        NotificationKind::CustodyRequestWaiting,
        EntityType::CustodyRequest,
        id,
        employee,
        NotificationParams {
            due_date: Some(wanted_on),
            ..NotificationParams::default()
        },
        None,
    )
    .await
}

/// Withdraws an APPROVED request that is still waiting: by the employee himself or with
/// `custody.assignment.manage` on him. 409 NOT_WAITING: a PENDING one is cancelled through its
/// approval request, a closed one stays. When HR closes it, the employee is told
/// (CUSTODY_REQUEST_CLOSED) and reads the reason on the request; 400 `reason` NOT_ALLOWED for his own.
/// Audited without the reason.
pub async fn cancel(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyRequestCloseInput,
) -> Result<CustodyRequest, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    if caller.grants(&mut tx, REQUEST_SUBMIT).await.is_err() {
        caller.grants(&mut tx, ASSIGNMENT_MANAGE).await?;
    }
    // The employee of a request never changes: his reach is checked before the row is held.
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let own = own_employee(&mut tx, caller).await? == Some(found.employee_id);
    if !own {
        require_on_record(&mut tx, caller, ASSIGNMENT_MANAGE, found.employee_id).await?;
    }
    let current = lock(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if current.status != CustodyRequestStatus::Approved {
        return Err(conflict(
            "Only a request that waits for the hand-over or the collection is cancelled here; a pending one is \
             cancelled through its approval request.",
            "status",
            "NOT_WAITING",
        ));
    }
    let mut problems = Vec::new();
    let reason = clean_text(input.reason.as_deref(), "reason", MAX_REASON, &mut problems);
    if own && reason.is_some() {
        problems.push(field_error("reason", "NOT_ALLOWED"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    sqlx::query(
        "UPDATE custody_requests SET status = 'CANCELLED', closed_at = now(), close_reason = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("close custody request"))?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: REQUEST_CANCELLED,
            entity_type: "custody_request",
            entity_id: Some(id),
            before: Some(json!({ "status": current.status })),
            after: Some(json!({ "status": after.status, "with_reason": reason.is_some() })),
        },
    )
    .await?;
    if !own {
        notices::to_employee_about(
            &mut tx,
            NotificationKind::CustodyRequestClosed,
            EntityType::CustodyRequest,
            id,
            after.employee_id,
            NotificationParams {
                due_date: Some(after.wanted_on),
                ..NotificationParams::default()
            },
            None,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

// --- what the assignments do to a request ---------------------------------------------------------

/// The hand-over answers `request`: an APPROVED ISSUE request of `employee` becomes COMPLETED. 409
/// `request_id` NOT_APPROVED for anything else (another employee's request answers the same).
pub(crate) async fn complete_issue(
    tx: &mut TenantTx,
    request: Uuid,
    employee: Uuid,
) -> Result<(), AppError> {
    let found = lock(tx, request).await?.filter(|r| {
        r.employee_id == employee
            && r.kind == CustodyRequestKind::Issue
            && r.status == CustodyRequestStatus::Approved
    });
    if found.is_none() {
        return Err(conflict(
            "The request is not an approved request of this employee for an item.",
            "request_id",
            "NOT_APPROVED",
        ));
    }
    set_status(tx, request, CustodyRequestStatus::Completed).await
}

/// The hand-over that answered `request` did not take place: it waits again.
pub(crate) async fn reopen_issue(tx: &mut TenantTx, request: Uuid) -> Result<(), AppError> {
    if lock(tx, request)
        .await?
        .is_some_and(|r| r.status == CustodyRequestStatus::Completed)
    {
        set_status(tx, request, CustodyRequestStatus::Approved).await?;
    }
    Ok(())
}

/// Closes the open request to give `assignment_id` back: COMPLETED when it came back, CANCELLED when
/// the hand-over itself was cancelled.
pub(crate) async fn close_returns(
    tx: &mut TenantTx,
    assignment_id: Uuid,
    status: CustodyRequestStatus,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE custody_requests SET status = $3, closed_at = now() \
         WHERE tenant_id = $1 AND assignment_id = $2 AND kind = 'RETURN' AND status IN ('PENDING', 'APPROVED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(assignment_id)
    .bind(status.db_value())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("close return request"))?;
    Ok(())
}

async fn set_status(
    tx: &mut TenantTx,
    id: Uuid,
    status: CustodyRequestStatus,
) -> Result<(), AppError> {
    let closed = matches!(
        status,
        CustodyRequestStatus::Rejected
            | CustodyRequestStatus::Cancelled
            | CustodyRequestStatus::Completed
    );
    sqlx::query(
        "UPDATE custody_requests SET status = $3, closed_at = CASE WHEN $4::boolean THEN now() END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(status.db_value())
    .bind(closed)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("move custody request"))?;
    Ok(())
}

/// The approval decision on an ISSUE request (the worker): APPROVED tells the custody officers.
/// `None` = not PENDING with that approval request (already decided, or not ours).
pub(crate) async fn apply_decision(
    tx: &mut TenantTx,
    id: Uuid,
    approval_request_id: Uuid,
    status: CustodyRequestStatus,
) -> Result<Option<CustodyRequestStatus>, AppError> {
    let Some(current) = lock(tx, id).await?.filter(|r| {
        r.status == CustodyRequestStatus::Pending
            && r.approval_request_id == Some(approval_request_id)
    }) else {
        return Ok(None);
    };
    set_status(tx, id, status).await?;
    sqlx::query("UPDATE custody_requests SET decided_at = now() WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("stamp custody request"))?;
    if status == CustodyRequestStatus::Approved {
        tell_officers(tx, id, current.employee_id, current.wanted_on).await?;
    }
    notices::publish(
        tx,
        REQUEST_DECIDED_EVENT,
        json!({ "request_id": id, "employee_id": current.employee_id, "status": status }),
    )
    .await?;
    Ok(Some(status))
}

// --- read ---------------------------------------------------------------------------------------

macro_rules! request_select {
    () => {
        "SELECT r.id, r.employee_id, r.kind, r.assignment_id, a.asset_code, a.name AS asset_name, r.wanted_on, \
                r.expected_return_on, r.reason, r.status, r.approval_request_id, r.decided_at, r.close_reason, r.created_at, \
                t.id AS type_ref, t.name_ar AS type_name_ar, t.name_en AS type_name_en, \
                t.number_kind AS type_number_kind \
         FROM custody_requests r \
         LEFT JOIN custody_assignments s ON s.tenant_id = r.tenant_id AND s.id = r.assignment_id \
         LEFT JOIN custody_assets a ON a.tenant_id = s.tenant_id AND a.id = s.asset_id \
         LEFT JOIN custody_types t ON t.tenant_id = r.tenant_id \
           AND (t.id = coalesce(r.type_id, a.type_id) \
                OR (r.type_id IS NULL AND a.type_id IS NULL AND t.seed_code = a.category)) \
         WHERE r.tenant_id = $1"
    };
}

/// Needs `custody.assignment.read` on the request's employee. 404 unknown or out of reach.
pub async fn get(
    module: &Custody,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<CustodyRequest, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_record(&mut tx, caller, ASSIGNMENT_READ, found.employee_id).await?;
    tx.commit().await?;
    Ok(found)
}

/// With `employee_id`: needs `custody.assignment.read` on that employee; without it: company-wide
/// read (scope ALL). Newest first.
pub async fn list(
    module: &Custody,
    caller: &Caller<'_>,
    filter: CustodyRequestFilter,
    page: &PageRequest,
) -> Result<CustodyRequestPage, AppError> {
    let (after_at, after_id) = page
        .cursor
        .as_deref()
        .map(decode_cursor)
        .transpose()?
        .unzip();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match filter.employee_id {
        Some(employee) => {
            require_on_employee(&mut tx, caller, ASSIGNMENT_READ, employee).await?;
        }
        None => caller.require(&mut tx, ASSIGNMENT_READ).await?,
    }
    let rows = sqlx::query(concat!(
        request_select!(),
        " AND ($2::uuid IS NULL OR r.employee_id = $2) AND ($3::text IS NULL OR r.kind = $3) \
          AND ($4::text IS NULL OR r.status = $4) \
          AND ($5::timestamptz IS NULL OR (r.created_at, r.id) < ($5, $6)) \
          ORDER BY r.created_at DESC, r.id DESC LIMIT $7"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.kind.map(CustodyRequestKind::db_value))
    .bind(filter.status.map(CustodyRequestStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list custody requests"))?;
    let mut items = rows
        .iter()
        .map(to_request)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode custody request"))?;
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = items.len() > limit;
    items.truncate(limit);
    let page = match items.last().filter(|_| more) {
        Some(last) => cursor_after(last.created_at, last.id)?,
        None => PageInfo::last(),
    };
    Ok(CustodyRequestPage { items, page })
}

async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<CustodyRequest>, AppError> {
    let row = sqlx::query(concat!(request_select!(), " AND r.id = $2"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find custody request"))?;
    row.as_ref()
        .map(to_request)
        .transpose()
        .map_err(query_failed("decode custody request"))
}

/// The request, row-locked for the rest of the transaction.
async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<Option<CustodyRequest>, AppError> {
    sqlx::query("SELECT id FROM custody_requests WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock custody request"))?;
    load(tx, id).await
}

fn to_request(row: &sqlx::postgres::PgRow) -> Result<CustodyRequest, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let status: String = row.try_get("status")?;
    let wanted: NaiveDate = row.try_get("wanted_on")?;
    let expected: Option<NaiveDate> = row.try_get("expected_return_on")?;
    let decided: Option<DateTime<Utc>> = row.try_get("decided_at")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    Ok(CustodyRequest {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        kind: if kind == CustodyRequestKind::Issue.db_value() {
            CustodyRequestKind::Issue
        } else {
            CustodyRequestKind::Return
        },
        custody_type: type_ref(row)?,
        assignment_id: row.try_get("assignment_id")?,
        asset_code: row.try_get("asset_code")?,
        asset_name: row.try_get("asset_name")?,
        wanted_on: CivilDate::from_naive(wanted),
        expected_return_on: expected.map(CivilDate::from_naive),
        reason: row.try_get("reason")?,
        status: CustodyRequestStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown status".into()))?,
        approval_request_id: row.try_get("approval_request_id")?,
        decided_at: decided.map(Timestamp::from_datetime),
        close_reason: row.try_get("close_reason")?,
        created_at: Timestamp::from_datetime(created),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn codes(input: &CustodyRequestInput) -> Vec<(String, String)> {
        check_input(input, day(11))
            .err()
            .map(|e| e.details.into_iter().map(|d| (d.field, d.code)).collect())
            .unwrap_or_default()
    }

    #[test]
    fn each_kind_names_its_own_fields() {
        let issue = CustodyRequestInput {
            kind: CustodyRequestKind::Issue,
            type_id: Some(Uuid::nil()),
            assignment_id: None,
            wanted_on: CivilDate::from_naive(day(11)),
            expected_return_on: Some(CivilDate::from_naive(day(20))),
            reason: Some(" للعمل ".into()),
        };
        assert_eq!(
            check_input(&issue, day(11)).unwrap().as_deref(),
            Some("للعمل")
        );
        let swapped = CustodyRequestInput {
            kind: CustodyRequestKind::Return,
            ..issue.clone()
        };
        let expected = [
            ("assignment_id", "REQUIRED"),
            ("type_id", "NOT_ALLOWED"),
            ("expected_return_on", "NOT_ALLOWED"),
        ]
        .map(|(field, code)| (field.to_owned(), code.to_owned()));
        assert_eq!(codes(&swapped), expected);
        let early = CustodyRequestInput {
            wanted_on: CivilDate::from_naive(day(10)),
            expected_return_on: Some(CivilDate::from_naive(day(9))),
            ..issue
        };
        let expected = [
            ("wanted_on", "IN_THE_PAST"),
            ("expected_return_on", "BEFORE_WANTED_ON"),
        ]
        .map(|(field, code)| (field.to_owned(), code.to_owned()));
        assert_eq!(codes(&early), expected);
    }

    #[test]
    fn statuses_round_trip() {
        for status in CustodyRequestStatus::ALL {
            assert_eq!(
                CustodyRequestStatus::from_db(status.db_value()),
                Some(status)
            );
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                json!(status.db_value())
            );
        }
    }
}
