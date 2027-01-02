//! LOCAL DEMO ONLY: synthetic leave data for the demo company (bin `demo-seed-leave`), on top of
//! the 40 synthetic employees of `people::demo`. Idempotent (nothing is written when the company
//! already has leave requests).
//!
//! - links two demo users to employees: the line manager (the admin when none is given) to the
//!   top manager, the demo employee to one of his reports (so the default chain shows "direct
//!   manager → HR");
//! - an annual-leave opening balance for every employee (0 – 7.5 days, 10 for the demo employee);
//! - past APPROVED annual and sick leave for some employees (history, `used` updated);
//! - PENDING requests through the real engine: one by the demo employee for himself, one by the
//!   admin on behalf of another employee.

use std::sync::Arc;

use access::{Caller, Principal, RoleAccess};
use audit::RequestMeta;
use chrono::{Days, NaiveDate};
use db::{Database, TenantTx};
use kernel::{AppError, CivilDate, SystemClock, TenantContext, UserId};
use people::directory::EmployeeFacts;
use serde_json::json;
use uuid::Uuid;

use crate::counting::counted_days;
use crate::law::PayTier;
use crate::requests::LeaveRequestInput;
use crate::types::version_at;
use crate::{Leave, ensure_setup, query_failed};

/// Nobody of the sample company has a final settlement when its leave is seeded. For sample data and tests only: the real ones are
/// `eos::leavers::KnownLeavers`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSettlements;

impl crate::cancel::Settlements for NoSettlements {
    fn sent_to<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: Uuid,
        _: bool,
    ) -> crate::cancel::SettledFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

/// What the seed wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DemoSummary {
    pub balances: usize,
    pub past_requests: usize,
    pub pending_requests: usize,
}

/// Seeds `tenant` (see the module docs). `admin_user` / `employee_user`: the demo users;
/// `manager_user` (T-0132): the line manager linked to the top manager instead of the admin, so
/// the admin is not the approver of his own company's first steps.
pub async fn seed_tenant(
    database: &Database,
    tenant: &TenantContext,
    admin_user: Uuid,
    employee_user: Uuid,
    manager_user: Option<Uuid>,
) -> Result<DemoSummary, AppError> {
    let leave = Leave::new(database.clone(), Arc::new(SystemClock))
        .with_settlements(Arc::new(NoSettlements));
    let today = leave.today();
    let mut summary = DemoSummary::default();
    let mut tx = database.begin_tenant(tenant).await?;
    ensure_setup(&mut tx).await?;
    let seeded: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM leave_requests WHERE tenant_id = $1)")
            .bind(tx.tenant().tenant_id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("check demo leave"))?;
    let employees = people::directory::active_employees(&mut tx).await?;
    if seeded || employees.is_empty() {
        tx.commit().await?;
        return Ok(summary);
    }
    let admin_membership = membership_of(&mut tx, admin_user).await?;
    let employee_membership = membership_of(&mut tx, employee_user).await?;
    let top_membership = match manager_user {
        Some(manager) => membership_of(&mut tx, manager).await?,
        None => admin_membership,
    };
    let top = employees.iter().find(|e| e.manager_id.is_none());
    let report = top.and_then(|top| employees.iter().find(|e| e.manager_id == Some(top.id)));
    if let (Some(top), Some(member)) = (top, top_membership) {
        people::directory::seed_user_link(&mut tx, top.id, member).await?;
    }
    if let (Some(report), Some(member)) = (report, employee_membership) {
        people::directory::seed_user_link(&mut tx, report.id, member).await?;
    }

    for (index, employee) in employees.iter().enumerate() {
        let opening = if report.is_some_and(|r| r.id == employee.id) {
            1_000
        } else {
            i64::try_from(index % 4).unwrap_or(0) * 250
        };
        let mut used = 0;
        if index % 4 == 1
            && let Some(days) =
                past_leave(&mut tx, employee, "annual", today, 70 + index, 2).await?
        {
            used += days * 100;
            summary.past_requests += 1;
        }
        if index % 7 == 3
            && past_leave(&mut tx, employee, "sick", today, 40 + index, 1)
                .await?
                .is_some()
        {
            summary.past_requests += 1;
        }
        sqlx::query(
            "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100) \
             VALUES ($1, $2, 'annual', $3, $4) ON CONFLICT DO NOTHING",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee.id)
        .bind(opening)
        .bind(used)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("seed demo balance"))?;
        summary.balances += 1;
    }
    tx.commit().await?;

    // Pending requests through the engine (approval request + history + audit), two weeks ahead.
    let meta = RequestMeta {
        request_id: None,
        ip: None,
    };
    let start = next_sunday(today.checked_add_days(Days::new(14)).unwrap_or(today));
    let end = start.checked_add_days(Days::new(1)).unwrap_or(start);
    if let (Some(member), Some(_)) = (employee_membership, report) {
        let caller = caller_for(tenant, employee_user, member);
        let input = request("annual", None, start, end);
        crate::requests::submit(&leave, &caller.as_caller(), &meta, &input).await?;
        summary.pending_requests += 1;
    }
    let other = employees
        .iter()
        .rev()
        .find(|e| Some(e.id) != report.map(|r| r.id) && Some(e.id) != top.map(|t| t.id));
    if let (Some(member), Some(other)) = (admin_membership, other) {
        let caller = caller_for(tenant, admin_user, member);
        let input = request("exam", Some(other.id), start, start);
        crate::requests::submit(&leave, &caller.as_caller(), &meta, &input).await?;
        summary.pending_requests += 1;
    }
    Ok(summary)
}

struct DemoCaller {
    principal: Principal,
}

impl DemoCaller {
    fn as_caller(&self) -> Caller<'_> {
        Caller {
            principal: self.principal,
            access: &RoleAccess,
        }
    }
}

fn caller_for(tenant: &TenantContext, user: Uuid, membership: Uuid) -> DemoCaller {
    DemoCaller {
        principal: Principal {
            tenant: *tenant,
            user_id: UserId::from_uuid(user),
            membership_id: membership,
        },
    }
}

fn request(
    code: &str,
    employee: Option<Uuid>,
    start: NaiveDate,
    end: NaiveDate,
) -> LeaveRequestInput {
    LeaveRequestInput {
        day_part: None,
        outside_window_reason: None,
        employee_id: employee,
        leave_type_code: code.to_owned(),
        start_date: CivilDate::from_naive(start),
        end_date: CivilDate::from_naive(end),
        note: None,
        paper_file_ids: Vec::new(),
        event_date: None,
    }
}

fn next_sunday(from: NaiveDate) -> NaiveDate {
    let mut day = from;
    while crate::law::iso_weekday(chrono::Datelike::weekday(&day)) != 7 {
        day = day.succ_opt().unwrap_or(day);
    }
    day
}

async fn membership_of(tx: &mut TenantTx, user: Uuid) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar("SELECT id FROM user_memberships WHERE tenant_id = $1 AND user_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(user)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find demo membership"))
}

/// A past APPROVED request without an approval run (history), `ago` days before `today`, `span`
/// calendar days long. Returns its counted days (`None` when it would start before the hire date
/// or count no day).
async fn past_leave(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    code: &str,
    today: NaiveDate,
    ago: usize,
    extra_days: u64,
) -> Result<Option<i64>, AppError> {
    let start = today
        .checked_sub_days(Days::new(u64::try_from(ago).unwrap_or(0)))
        .ok_or_else(AppError::internal)?;
    let end = start
        .checked_add_days(Days::new(extra_days))
        .ok_or_else(AppError::internal)?;
    let Some(leave_type) = version_at(tx, code, start).await? else {
        return Ok(None);
    };
    if start < employee.hire_date {
        return Ok(None);
    }
    let counted = counted_days(tx, leave_type.day_count, start, end, Some(employee)).await?;
    let days = counted.days;
    if days == 0 {
        return Ok(None);
    }
    // A short first sick leave is in the full-pay tier, like every other type at its own pay.
    let breakdown = vec![PayTier {
        days: i32::try_from(days).map_err(|_| AppError::internal())?,
        pay_bp: leave_type.pay_bp,
    }];
    sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at, counted_dates) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'APPROVED', now(), $9)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(leave_type.id)
    .bind(code)
    .bind(start)
    .bind(end)
    .bind(i32::try_from(days).map_err(|_| AppError::internal())?)
    .bind(json!(breakdown))
    .bind(counted.dates.as_slice())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("seed past leave"))?;
    Ok(Some(days))
}
