//! LOCAL DEMO ONLY: synthetic attendance for the demo company (bin `demo-seed-time`), on top of
//! the 40 synthetic employees of `people::demo` and the leave seed. Idempotent (nothing is written
//! when the company already has punches).
//!
//! - the default shift (08:00–17:00, 15 minutes grace) plus an EARLY shift (07:00–16:00) assigned
//!   to one org unit;
//! - punches from the first day of the previous calendar month up to yesterday for every employee on his work days, skipping
//!   holidays and approved leave: mostly on time, some late arrivals, some early leaves, a few
//!   absences and missing check-outs — deterministic, so every demo run looks the same;
//! - a PENDING correction by the demo employee for a day he forgot to check out.

use std::sync::Arc;

use access::{Caller, Principal, RoleAccess};
use audit::RequestMeta;
use chrono::{Datelike, Duration, Months, NaiveDate, NaiveTime};
use db::{Database, TenantTx};
use kernel::{AppError, CivilDate, SystemClock, TenantContext, Timestamp, UserId};
use uuid::Uuid;

use crate::compute::local_instant;
use crate::corrections::CorrectionInput;
use crate::punches::{PunchSource, insert_many};
use crate::shifts::load_book;
use crate::{AbsenceCalendar, Attendance, ensure_setup, query_failed};

/// What the seed wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DemoSummary {
    pub shifts: usize,
    pub punches: i64,
    pub corrections: usize,
}

/// Seeds `tenant` (see the module docs). `employee_user`: the demo employee's user.
pub async fn seed_tenant(
    database: &Database,
    calendar: Arc<dyn AbsenceCalendar>,
    tenant: &TenantContext,
    employee_user: Uuid,
) -> Result<DemoSummary, AppError> {
    let module = Attendance::new(database.clone(), Arc::new(SystemClock), calendar);
    let today = module.today();
    let this_month = today.with_day(1).ok_or_else(AppError::internal)?;
    let from = this_month
        .checked_sub_months(Months::new(1))
        .ok_or_else(AppError::internal)?;
    // T-0140 (UAT L10): up to yesterday, so the current month has punches too (a run of this
    // month does not see everyone absent).
    let to = today.pred_opt().ok_or_else(AppError::internal)?;
    let mut summary = DemoSummary::default();

    let mut tx = database.begin_tenant(tenant).await?;
    ensure_setup(&mut tx).await?;
    let t = *tx.tenant().tenant_id.as_uuid();
    let seeded: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM time_punches WHERE tenant_id = $1)")
            .bind(t)
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("check demo punches"))?;
    let employees = people::directory::active_employees(&mut tx).await?;
    if seeded || employees.is_empty() {
        tx.commit().await?;
        return Ok(summary);
    }
    // An EARLY shift for the first org unit that has employees.
    if let Some(unit) = employees.iter().find_map(|e| e.org_unit_id) {
        let shift: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, grace_minutes, work_days) \
             VALUES ($1, 'EARLY', 'الدوام المبكر', 'Early shift', TIME '07:00', TIME '16:00', 10, '{7,1,2,3,4}') \
             ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(t)
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("seed demo shift"))?;
        if let Some(shift) = shift {
            sqlx::query(
                "INSERT INTO time_shift_assignments (tenant_id, shift_id, org_unit_id, effective_from) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(t)
            .bind(shift)
            .bind(unit)
            .bind(from)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("seed demo shift assignment"))?;
            summary.shifts += 1;
        }
    }

    let employee_membership = membership_of(&mut tx, employee_user).await?;
    let demo_employee = match employee_membership {
        Some(member) => people::directory::employee_of_membership(&mut tx, member).await?,
        None => None,
    };
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let book = load_book(&mut tx).await?;
    let holidays = module.calendar.holidays(&mut tx, from, to).await?;
    let leaves = module
        .calendar
        .approved_leave(&mut tx, &ids, from, to)
        .await?;
    let (mut who, mut when, mut direction) = (Vec::new(), Vec::new(), Vec::new());
    let mut forgotten: Option<(NaiveDate, NaiveTime)> = None;
    for (index, employee) in employees.iter().enumerate() {
        let units = match employee.org_unit_id {
            Some(_) => people::directory::subject_of_employee(&mut tx, employee.id)
                .await?
                .map(|s| s.org_units)
                .unwrap_or_default(),
            None => Vec::new(),
        };
        let mut date = from;
        let mut work_day = 0u32;
        while date <= to {
            let next = date.succ_opt().ok_or_else(AppError::internal)?;
            let on_leave = leaves
                .iter()
                .any(|l| l.employee_id == employee.id && l.start <= date && date <= l.end);
            let shift = book.shift_for(employee.id, &units, date).map(|(_, r)| r);
            let Some(shift) = shift.filter(|s| s.works_on(date)) else {
                date = next;
                continue;
            };
            if date < employee.hire_date || holidays.contains(&date) || on_leave {
                date = next;
                continue;
            }
            work_day += 1;
            let roll = pseudo(index, date);
            let (start, end) = shift.bounds(date);
            if roll < 4 {
                date = next; // absent
                continue;
            }
            let jitter = Duration::seconds(i64::from(roll % 50));
            let arrive = if roll < 16 {
                start + Duration::minutes(i64::from(16 + roll * 3)) + jitter
            } else {
                start - Duration::minutes(i64::from(roll % 20)) + jitter
            };
            who.push(employee.id);
            when.push(arrive);
            direction.push("IN");
            let demo_forgets = Some(employee.id) == demo_employee && work_day == 8;
            if demo_forgets {
                forgotten = Some((date, shift.end));
            } else if !roll.is_multiple_of(29) {
                let leave = if roll.is_multiple_of(13) {
                    end - Duration::minutes(i64::from(20 + roll % 40)) + jitter
                } else {
                    end + Duration::minutes(i64::from(roll % 25)) + jitter
                };
                who.push(employee.id);
                when.push(leave);
                direction.push("OUT");
            }
            date = next;
        }
    }
    summary.punches =
        insert_many(&mut tx, &who, &when, &direction, PunchSource::Import, None).await?;
    tx.commit().await?;

    if let (Some(member), Some((date, end))) = (employee_membership, forgotten) {
        let caller = Caller {
            principal: Principal {
                tenant: *tenant,
                user_id: UserId::from_uuid(employee_user),
                membership_id: member,
            },
            access: &RoleAccess,
        };
        let input = CorrectionInput {
            employee_id: None,
            work_date: CivilDate::from_naive(date),
            check_in_at: None,
            check_out_at: Some(Timestamp::from_datetime(local_instant(date, end))),
            reason: "Forgot to check out (synthetic demo)".to_owned(),
        };
        crate::corrections::submit(&module, &caller, &RequestMeta::default(), &input).await?;
        summary.corrections += 1;
    }
    Ok(summary)
}

/// 0–99, deterministic per employee and day.
fn pseudo(index: usize, date: NaiveDate) -> u32 {
    let index = u32::try_from(index % 10_000).unwrap_or(0);
    let mut x = index
        .wrapping_mul(2_654_435_761)
        .wrapping_add(date.ordinal().wrapping_mul(40_503))
        .wrapping_add(u32::try_from(date.year()).unwrap_or(0));
    x ^= x >> 13;
    x = x.wrapping_mul(1_274_126_177);
    x ^= x >> 16;
    x % 100
}

async fn membership_of(tx: &mut TenantTx, user: Uuid) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar("SELECT id FROM user_memberships WHERE tenant_id = $1 AND user_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(user)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find demo membership"))
}
