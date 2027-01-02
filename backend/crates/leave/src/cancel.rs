//! HR takes back an APPROVED leave that was entered wrongly (card T-0221).
//!
//! [`cancel`] undoes, in one transaction, everything the approval did:
//! - the request becomes CANCELLED with who, when and why; nothing of it is deleted, and the approval
//!   itself stays approved (it was);
//! - an ACCRUAL balance gets back exactly the days the approval took (`used_x100`, the running total
//!   the decision job writes). Every other balance, the carry-over of each service year and the sick
//!   tiers are computed from the APPROVED requests, so they follow by themselves;
//! - attendance, the roster and the Today board read APPROVED leave, so the days are again what they
//!   were without it; a day of a confirmed attendance sheet becomes a difference ([`fact_changed`]);
//! - the tasks a rule opened for this leave and nobody finished are cancelled by the task engine
//!   (`record.state_changed` with `cancelled`); finished ones stay;
//! - the employee is told (LEAVE_CANCELLED) and it is audited, both without the reason.
//!
//! Payroll: a leave with a day in a LOCKED run is refused ([`PAYROLL_LOCKED`]): that month is paid and
//! HR corrects it with an entry in the next run. Any other run stays as it is: payroll itself refuses
//! to send or lock a run whose pay would be different now (T-0217, T-0219).
//!
//! Final settlement: once one was sent or confirmed, a leave it counted is refused ([`SETTLED`]), for it is never worked out
//! again after the confirmation and no run or list would show the difference.
//!
//! A change of it that waits for approval (T-0153) is closed with it.
//!
//! Locks: the request first, as the decision job does, then the pay runs (shared, never waiting).

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use access::Caller;
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use attendance::PayrollLocks;
use attendance::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::{AppError, CivilDate, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::balances::balance_of;
use crate::law::BalanceRule;
use crate::requests::{LeaveRequest, LeaveStatus, hide_private, load};
use crate::types::{LeaveType, current_versions, version};
use crate::{LEAVE_MANAGE, Leave, conflict, invalid, query_failed, require_on_employee};

pub const REQUEST_CANCELLED: Action = Action::new("leave.request.cancel_approved");
/// Characters of the reason (CHECK of migration 0048).
const REASON: std::ops::RangeInclusive<usize> = 10..=300;
/// The state change of a record, as the task engine reads it (`tasks::engine::RECORD_STATE_CHANGED`).
const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");

/// Detail code: the caller's own leave.
pub const OWN_LEAVE: &str = "OWN_LEAVE";
/// 409 detail code: only an APPROVED leave is taken back (a waiting one is cancelled in its approval).
pub const NOT_APPROVED: &str = "NOT_APPROVED";
/// 409 detail code: a day of the leave is in a locked pay run.
pub const PAYROLL_LOCKED: &str = "PAYROLL_LOCKED";
/// 409 `settlement` detail code: a final settlement that was sent or confirmed counted the days of this leave.
pub const SETTLED: &str = "SETTLED";

// --- the pay runs, as leave sees them -------------------------------------------------------------

/// The state of a pay run, as payroll names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeavePayRunStatus {
    Draft,
    Calculated,
    /// Sent for approval.
    Reviewed,
    Approved,
    Locked,
}

/// A pay run with a day of the leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeavePayRun {
    pub run_id: Uuid,
    pub legal_entity_id: Uuid,
    pub period_start: CivilDate,
    pub period_end: CivilDate,
    pub status: LeavePayRunStatus,
}

/// The days [`PayRuns`] is asked about.
#[derive(Debug, Clone, Copy)]
pub struct LeaveDays<'a> {
    pub employee_id: Uuid,
    /// The legal entities he belonged to on these days.
    pub legal_entities: &'a [Uuid],
    pub from: NaiveDate,
    pub to: NaiveDate,
}

pub type PayRunsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<LeavePayRun>, AppError>> + Send + 'a>>;

/// What leave needs to know of payroll (payroll depends on leave, so it comes in through this port;
/// `payroll::time_locks::LockedMonths` implements it): the runs with a day of `days` that hold a
/// payslip of the employee or belong to one of his legal entities, oldest first. `hold` keeps them
/// from moving until the caller's transaction ends; 409 `PAYROLL_BUSY` while one is being processed, and when one was locked
/// after the transaction began (what it writes would look older than the lock). It answers the confirmed
/// attendance sheets too (T-0293).
pub trait PayRuns: PayrollLocks {
    fn with_days_of<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        days: LeaveDays<'a>,
        hold: bool,
    ) -> PayRunsFuture<'a>;
}

pub type SettledFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<NaiveDate>, AppError>> + Send + 'a>>;

/// What leave needs to know of final settlements (`eos` depends on leave, so it comes in through this port;
/// `eos::leavers::KnownLeavers` implements it).
pub trait Settlements: Send + Sync {
    /// The latest last working day in a settlement of `employee` that was sent or confirmed. `hold` keeps every open one of his
    /// from being sent or decided until the caller's transaction ends; 409 `PAYROLL_BUSY` while one is being processed.
    fn sent_to<'a>(&'a self, tx: &'a mut TenantTx, employee: Uuid, hold: bool)
    -> SettledFuture<'a>;
}

/// [`approvals::TakenBack`]: the leaves among these requests that HR took back (T-0230).
#[derive(Debug, Clone, Copy, Default)]
pub struct TakenBackLeaves;

impl approvals::TakenBack for TakenBackLeaves {
    fn request_type_code(&self) -> &'static str {
        crate::APPROVAL_TYPE_CODE
    }

    fn taken_back<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        request_ids: &'a [Uuid],
    ) -> approvals::org::OrgFuture<'a, HashMap<Uuid, DateTime<Utc>>> {
        Box::pin(async move {
            let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
                "SELECT approval_request_id, cancelled_at FROM leave_requests \
                 WHERE tenant_id = $1 AND approval_request_id = ANY($2) AND cancelled_at IS NOT NULL",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(request_ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read leaves taken back"))?;
            Ok(rows.into_iter().collect())
        })
    }
}

// --- shapes ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CancelLeaveInput {
    /// Why, 10–300 characters. The employee can read it on the leave.
    pub reason: String,
}

/// How an approved leave was taken back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveCancellation {
    pub cancelled_at: Timestamp,
    pub cancelled_by_membership_id: Uuid,
    pub reason: String,
}

/// Why a leave cannot be taken back here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveCancellationRefusal {
    /// A day of it is in a locked pay run: correct it with an entry in the next run.
    PayrollLocked,
}

/// The balance before and after taking the leave back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveBalanceChange {
    /// The day both numbers are counted for.
    pub as_of: CivilDate,
    /// Hundredths of a day.
    pub available_before_x100: i64,
    /// Hundredths of a day. May grow by less than the days of the leave: the carry-over cap also
    /// applies to days that come back to a finished service year.
    pub available_after_x100: i64,
}

/// What taking an approved leave back would do. Nothing is changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveCancellationPreview {
    pub leave_request_id: Uuid,
    pub employee_id: Uuid,
    /// `private` when the reader may not see the type (T-0178 R8, T-0247).
    pub leave_type_code: String,
    pub start_date: CivilDate,
    pub end_date: CivilDate,
    /// The counted days that come back (the counted dates: 1 for a half-day leave).
    pub days: i32,
    /// Hundredths of a day the leave took (T-0253): `days` x 100, or 50 for a half day. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub days_x100: i64,
    /// Null for a type without a balance (unpaid, marriage, …).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub balance: Option<LeaveBalanceChange>,
    /// The pay runs with a day of the leave, oldest first. One that is CALCULATED, REVIEWED or APPROVED
    /// must be calculated again when its pay changes.
    pub pay_runs: Vec<LeavePayRun>,
    /// Null = it can be taken back.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub refusal: Option<LeaveCancellationRefusal>,
}

// --- services -------------------------------------------------------------------------------------

/// What [`cancel`] would do, for the screen to show before the confirmation. The same permission and
/// refusals, but a locked pay run is an answer (`refusal`), so the screen can name the month.
///
/// The balance is not estimated: the leave is taken back, counted and rolled back.
pub async fn preview(
    leave: &Leave,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<LeaveCancellationPreview, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (employee, request) = open(&mut tx, caller, id).await?;
    if request.status != LeaveStatus::Approved {
        return Err(not_approved());
    }
    let days = (request.start_date.as_naive(), request.end_date.as_naive());
    refuse_settled_leave(leave, &mut tx, &employee, &request, false).await?;
    let pay_runs = runs_of(leave, &mut tx, &employee, days, false).await?;
    let today = leave.today();
    let counted = current_versions(&mut tx, today)
        .await?
        .into_iter()
        .find(|t| t.code == request.leave_type_code && t.balance_rule != BalanceRule::None);
    // A leave counts from its start on, in the sick year of the day asked for: one that is still to come is
    // looked at on its start.
    let as_of = match &counted {
        Some(t) if t.balance_rule == BalanceRule::SickTiers => {
            today.max(request.start_date.as_naive())
        }
        _ => today,
    };
    let before = available(&mut tx, &employee, counted.as_ref(), as_of).await?;
    let by = caller.principal.membership_id;
    take_back(&mut tx, &request, by, "Preview, rolled back").await?;
    let after = available(&mut tx, &employee, counted.as_ref(), as_of).await?;
    // B11 (T-0247): the right to take a leave back is not the circle of its type.
    let mut request = request;
    hide_private(&mut tx, caller, std::slice::from_mut(&mut request)).await?;
    tx.rollback().await?;
    Ok(LeaveCancellationPreview {
        leave_request_id: request.id,
        employee_id: request.employee_id,
        leave_type_code: request.leave_type_code,
        start_date: request.start_date,
        end_date: request.end_date,
        days: request.days,
        days_x100: request.days_x100,
        balance: before.zip(after).map(|(before, after)| LeaveBalanceChange {
            as_of: CivilDate::from_naive(as_of),
            available_before_x100: before,
            available_after_x100: after,
        }),
        refusal: any_locked(&pay_runs).then_some(LeaveCancellationRefusal::PayrollLocked),
        pay_runs,
    })
}

/// Takes an approved leave back (see the module docs). Needs `leave.type.manage` on the employee, and
/// nobody does it for his own leave (400 [`OWN_LEAVE`]). 409 [`NOT_APPROVED`], [`SETTLED`], [`PAYROLL_LOCKED`], or
/// `PAYROLL_BUSY` (try again). Pressed again: the cancelled leave as it is, nothing happens twice.
pub async fn cancel(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CancelLeaveInput,
) -> Result<LeaveRequest, AppError> {
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (employee, mut request) = open(&mut tx, caller, id).await?;
    if request.cancellation.is_some() {
        hide_private(&mut tx, caller, std::slice::from_mut(&mut request)).await?;
        tx.commit().await?;
        return Ok(request);
    }
    if request.status != LeaveStatus::Approved {
        return Err(not_approved());
    }
    let days = (request.start_date.as_naive(), request.end_date.as_naive());
    refuse_settled_leave(leave, &mut tx, &employee, &request, true).await?;
    let pay_runs = runs_of(leave, &mut tx, &employee, days, true).await?;
    if any_locked(&pay_runs) {
        return Err(conflict(
            "A day of this leave is in a locked pay run. Correct it with an entry in the next run.",
            "pay_run",
            PAYROLL_LOCKED,
        ));
    }
    let returned_x100 =
        take_back(&mut tx, &request, caller.principal.membership_id, reason).await?;
    let fact = FactDays {
        employee_id: request.employee_id,
        from: request.start_date.as_naive(),
        to: request.end_date.as_naive(),
    };
    // Boxed: it computes the days again, a large future inside this one.
    Box::pin(fact_changed(
        leave.sheet_ports(),
        &mut tx,
        &[fact],
        SheetDifferenceCause::Leave,
    ))
    .await?;
    end_open_tasks(&mut tx, &request).await?;
    let actor = Actor::from_principal(&caller.principal);
    crate::changes::close_open(leave, &mut tx, (&actor, meta), id).await?;
    tell(&mut tx, &employee, &request).await?;
    let runs: Vec<Uuid> = pay_runs.iter().map(|run| run.run_id).collect();
    audit::record(
        &mut tx,
        &actor,
        meta,
        AuditEvent {
            action: REQUEST_CANCELLED,
            entity_type: "leave_request",
            entity_id: Some(id),
            before: Some(json!({ "status": LeaveStatus::Approved })),
            after: Some(json!({
                "status": LeaveStatus::Cancelled, "employee_id": request.employee_id,
                "leave_type_code": request.leave_type_code, "start_date": request.start_date,
                "end_date": request.end_date, "days": request.days, "days_x100": request.days_x100,
                "balance_returned_x100": returned_x100, "pay_run_ids": runs,
            })),
        },
    )
    .await?;
    let mut cancelled = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    hide_private(&mut tx, caller, std::slice::from_mut(&mut cancelled)).await?;
    tx.commit().await?;
    tracing::info!(leave_request_id = %id, "approved leave taken back");
    Ok(cancelled)
}

/// The leave, held, for a caller who may take it back: 403 without the right, 404 for an unknown one.
async fn open(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<(EmployeeFacts, LeaveRequest), AppError> {
    caller.grants(tx, LEAVE_MANAGE).await?;
    sqlx::query("SELECT id FROM leave_requests WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock leave request"))?;
    let request = load(tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee = require_on_employee(tx, caller, LEAVE_MANAGE, request.employee_id).await?;
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(request.employee_id) {
        return Err(invalid("leave_request_id", OWN_LEAVE));
    }
    Ok((employee, request))
}

/// APPROVED → CANCELLED, and the days back to the balance they were taken from. Returns the hundredths
/// of a day given back (0 for a type whose balance is computed or that has none).
pub(crate) async fn take_back(
    tx: &mut TenantTx,
    request: &LeaveRequest,
    by: Uuid,
    reason: &str,
) -> Result<i64, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // The rule of the type VERSION the request was counted with, as the approval read it.
    let rule: String = sqlx::query_scalar(
        "UPDATE leave_requests r SET status = 'CANCELLED', cancelled_at = now(), cancelled_by_membership_id = $3, \
         cancel_reason = $4 FROM leave_types t WHERE r.tenant_id = $1 AND r.id = $2 AND r.status = 'APPROVED' \
         AND t.tenant_id = r.tenant_id AND t.id = r.leave_type_id RETURNING t.balance_rule",
    )
    .bind(tenant)
    .bind(request.id)
    .bind(by)
    .bind(reason)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("take back leave request"))?;
    if rule != BalanceRule::Accrual.db_value() {
        return Ok(0);
    }
    let days_x100 = request.days_x100;
    let returned = sqlx::query(
        "UPDATE leave_balances SET used_x100 = used_x100 - $4 \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND used_x100 >= $4",
    )
    .bind(tenant)
    .bind(request.employee_id)
    .bind(&request.leave_type_code)
    .bind(days_x100)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("return leave days"))?;
    if returned.rows_affected() != 1 {
        // Imported history whose days were never counted: giving them back would invent a balance.
        return Err(conflict(
            "The days of this leave are not in the used days of the balance.",
            "balance",
            "DAYS_NOT_COUNTED",
        ));
    }
    Ok(days_x100)
}

pub(crate) async fn available(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: Option<&LeaveType>,
    as_of: NaiveDate,
) -> Result<Option<i64>, AppError> {
    match leave_type {
        Some(t) => Ok(Some(
            balance_of(tx, employee, t, as_of).await?.available_x100,
        )),
        None => Ok(None),
    }
}

/// The one rule of it: did a final settlement that was sent or confirmed count the days from `from` on, which a leave takes or
/// gives back? It pays the salary up to the last working day, and the balance of a leave that is earned: that one holds every
/// leave of the same service, later ones too. Somebody who was hired again after it has a new balance.
pub(crate) async fn in_settlement(
    leave: &Leave,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    from: NaiveDate,
    hold: bool,
) -> Result<bool, AppError> {
    // Without them nobody can say whether the leave was paid, so nothing changes.
    let settlements = leave.settlements.as_ref().ok_or_else(|| {
        tracing::error!("leave is not connected to the final settlements");
        AppError::internal()
    })?;
    let last = settlements.sent_to(tx, employee.id, hold).await?;
    Ok(last.is_some_and(|last| {
        from <= last
            || (leave_type.balance_rule == BalanceRule::Accrual && employee.hire_date <= last)
    }))
}

/// 409 [`SETTLED`] when [`in_settlement`]: for a new leave, a change of one and its take-back alike.
pub(crate) async fn refuse_settled(
    leave: &Leave,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    from: NaiveDate,
    hold: bool,
) -> Result<(), AppError> {
    if in_settlement(leave, tx, employee, leave_type, from, hold).await? {
        return Err(conflict(
            "A final settlement that was sent or confirmed counted these days. While it waits for approval, let it be returned first; once it is confirmed, settle the difference by hand.",
            "settlement",
            SETTLED,
        ));
    }
    Ok(())
}

/// [`refuse_settled`] for the whole of a stored leave.
pub(crate) async fn refuse_settled_leave(
    leave: &Leave,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    request: &LeaveRequest,
    hold: bool,
) -> Result<(), AppError> {
    let leave_type = version(tx, request.leave_type_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let from = request.start_date.as_naive();
    refuse_settled(leave, tx, employee, &leave_type, from, hold).await
}

/// The pay runs with a day of `from..=to`, oldest first.
pub(crate) async fn runs_of(
    leave: &Leave,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    (from, to): (NaiveDate, NaiveDate),
    hold: bool,
) -> Result<Vec<LeavePayRun>, AppError> {
    // Without payroll nobody can say whether the month is paid, so nothing is taken back.
    let runs = leave.pay_runs.as_ref().ok_or_else(|| {
        tracing::error!("leave is not connected to payroll");
        AppError::internal()
    })?;
    let entities: Vec<Uuid> =
        people::entities::entity_histories(tx, std::slice::from_ref(employee))
            .await?
            .get(&employee.id)
            .map(|history| history.between(from, to).into_iter().collect())
            .unwrap_or_default();
    let days = LeaveDays {
        employee_id: employee.id,
        legal_entities: &entities,
        from,
        to,
    };
    runs.with_days_of(tx, days, hold).await
}

pub(crate) fn any_locked(runs: &[LeavePayRun]) -> bool {
    runs.iter().any(|r| r.status == LeavePayRunStatus::Locked)
}

/// The task engine cancels the open tasks its rules made for this leave and tells who had them. A rule
/// may hang its task on the leave or on its request, so both are named.
pub(crate) async fn end_open_tasks(
    tx: &mut TenantTx,
    request: &LeaveRequest,
) -> Result<(), AppError> {
    let records = [
        Some(("LEAVE_REQUEST", request.id)),
        request.approval_request_id.map(|id| ("REQUEST", id)),
    ];
    for (record_type, record_id) in records.into_iter().flatten() {
        let payload = json!({
            "record_type": record_type, "record_id": record_id, "state": "CANCELLED", "cancelled": true,
        });
        jobs::publish(tx, DomainEvent::new(RECORD_STATE_CHANGED, payload))
            .await
            .map_err(|_| AppError::internal())?;
    }
    Ok(())
}

/// LEAVE_CANCELLED to the employee's own user (no user = nobody to tell).
pub(crate) async fn tell(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    request: &LeaveRequest,
) -> Result<(), AppError> {
    let Some(membership) = employee.membership_id else {
        return Ok(());
    };
    let notice = Notice::new(
        NotificationKind::LeaveCancelled,
        EntityType::LeaveRequest,
        request.id,
    )
    .about(Some(employee.id))
    .with(NotificationParams {
        due_date: Some(request.start_date),
        ..NotificationParams::default()
    });
    alerts::notify(tx, &notice, &[membership]).await?;
    Ok(())
}

fn not_approved() -> AppError {
    conflict(
        "Only an approved leave can be taken back.",
        "status",
        NOT_APPROVED,
    )
}
