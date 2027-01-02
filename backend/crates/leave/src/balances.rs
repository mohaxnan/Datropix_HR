//! Balances per employee (card T-0118 D2, D3, D5), in hundredths of a day:
//! - ACCRUAL (annual): entitled = accrued from the hire date to `as_of` (or the end date);
//!   available = entitled + adjustments − used − pending;
//! - SICK_TIERS (sick): entitled = the tier total; used / pending = the sick days of the sick year `as_of`
//!   falls in (Art. 117: it starts with the first sick leave, T-0228), of leaves that start by `as_of`.
//!
//! `used` of ACCRUAL types is the stored total of APPROVED requests (written by the decision job),
//! `pending` is computed from PENDING requests.
//!
//! The annual type earns by the employee's entitlement rows from their dates on (T-0252 S1, [`crate::entitlements`]),
//! never below the law; before the first row, or without one, by the type version as before.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::law::{self, BalanceRule, DayUnit, HeldEntitlement, RateSchedule};
use crate::payroll::ANNUAL_TYPE_CODE;
use crate::privacy::PrivateLeave;
use crate::tiers::{self, DaysOff, StoredLeave, YearUse};
use crate::types::{LeaveType, current_versions};
use crate::years::{self, DueYearEnd, YearPolicy};
use crate::{
    LEAVE_MANAGE, LEAVE_READ, Leave, ensure_setup, field_error, is_type_code, query_failed,
    require_on_employee,
};

pub const BALANCE_ADJUST: Action = Action::new("leave.balance.adjust");
/// Largest single adjustment: 366 days.
pub const MAX_ADJUSTMENT_X100: i64 = 36_600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveBalance {
    /// `private` when the reader may not see the type (T-0178 R8, T-0247).
    pub leave_type_code: String,
    pub balance_rule: BalanceRule,
    /// Hundredths of a day: accrued (ACCRUAL) or the tier total (SICK_TIERS).
    pub entitled_x100: i64,
    /// Manual adjustments (opening balance, corrections).
    pub adjustment_x100: i64,
    /// APPROVED days.
    pub used_x100: i64,
    /// Days of PENDING requests.
    pub pending_x100: i64,
    /// Days lost at past leave-year ends by the year-end rule (ACCRUAL only): above the carry-over cap, or all of
    /// them for a reset (T-0252 S3); a year end the daily job wrote keeps its lapsed days.
    pub forfeited_x100: i64,
    /// entitled + adjustment − used − pending − forfeited (may be negative after a correction).
    pub available_x100: i64,
    /// Why `available` is lower than entitled + adjustment − used − pending (T-0140, UAT L12);
    /// null when every day counts.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub not_counted: Option<LeaveNotCounted>,
    /// SICK_TIERS only: the sick year the numbers are of. Left out when none runs on that day: the next sick
    /// day starts one, with all days free.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sick_year: Option<LeaveSickYear>,
    /// ACCRUAL, on the balance list (`GET .../balances`) only: the figures of the leave year `as_of` falls in (T-0252
    /// S4). Left out elsewhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breakdown: Option<LeaveBalanceBreakdown>,
    /// SICK_TIERS, on the balance list only: what is left of each pay tier in the sick year, in tier order (T-0252 S4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiers_left: Option<Vec<LeaveTierLeft>>,
}

/// The leave year of an ACCRUAL balance on `as_of` (T-0252 S4), in hundredths of a day. They add up:
/// `available_x100` = `opening_x100` + `earned_x100` − `taken_x100` − `booked_x100` − `pending_x100` (of the balance).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveBalanceBreakdown {
    /// The first day of the leave year (the hire date in the first year).
    pub year_start: CivilDate,
    /// Its last day (the day before the next year end).
    pub year_last_day: CivilDate,
    /// Held when the year started: carried from the year before after the year-end rule, or in the first year the
    /// opening balance (adjustments, less used days no request explains).
    pub opening_x100: i64,
    /// Earned from the year start up to `as_of` (or the end of employment).
    pub earned_x100: i64,
    /// APPROVED requests of this year that started by `as_of`.
    pub taken_x100: i64,
    /// APPROVED requests that start after `as_of`, this year or later.
    pub booked_x100: i64,
    /// The part of `booked_x100` that starts in the next leave year or later.
    pub booked_next_year_x100: i64,
    /// What the balance will hold when the year ends, before the year-end rule: everything earned by then, less the
    /// APPROVED and PENDING requests that start this year (at the end of employment when it comes first).
    pub projected_year_end_x100: i64,
    /// What the year-end rule would take of it (`leave.annual_year_end`); 0 when employment ends first.
    pub projected_lapse_x100: i64,
}

/// One pay tier of a sick balance and what is left of it (T-0252 S4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveTierLeft {
    /// Basis points of the wage (10000 = full pay).
    pub pay_bp: i32,
    pub days: i32,
    /// Hundredths of a day left, after the APPROVED and PENDING days of the sick year (filled tier by tier).
    pub left_x100: i64,
}

/// A sick year (Art. 117): 12 months from the first sick day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveSickYear {
    pub first_day: CivilDate,
    pub last_day: CivilDate,
}

impl LeaveSickYear {
    fn from(first: NaiveDate) -> Self {
        let after = law::after_sick_year(first);
        LeaveSickYear {
            first_day: CivilDate::from_naive(first),
            last_day: CivilDate::from_naive(after.pred_opt().unwrap_or(after)),
        }
    }
}

/// Days of a balance that are not counted, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveNotCounted {
    /// Hundredths of a day (= `forfeited_x100`), > 0.
    pub days_x100: i64,
    pub reason: LeaveNotCountedReason,
    /// The company's carry-over cap (setting `leave.annual_carry_over_max_days`); 0 when the year-end rule is
    /// `RESET` or `CARRY_ALL` (setting `leave.annual_year_end`).
    pub carry_over_max_days: i32,
}

/// CARRY_OVER_CAP = lost at past leave-year ends by the year-end rule (above the carry-over cap, or a reset).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveNotCountedReason {
    CarryOverCap,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BalanceList {
    pub employee_id: Uuid,
    pub as_of: CivilDate,
    /// No row of a private type for a reader outside the employee herself and the holders of `leave.paper.open` with
    /// her in scope (T-0178 R8, T-0247).
    pub items: Vec<LeaveBalance>,
}

/// Add (or with a negative value, remove) days to an ACCRUAL balance — e.g. the opening balance
/// carried over from the previous system.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct BalanceAdjustmentInput {
    pub leave_type_code: String,
    /// Hundredths of a day, not 0, at most ±36600.
    pub days_x100: i64,
}

/// Needs `leave.read` on the employee. `as_of` defaults to today (Saudi time).
pub async fn get(
    leave: &Leave,
    caller: &Caller<'_>,
    employee_id: Uuid,
    as_of: Option<CivilDate>,
) -> Result<BalanceList, AppError> {
    let as_of = as_of.map_or_else(|| leave.today(), |date| date.as_naive());
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, LEAVE_READ, employee_id).await?;
    ensure_setup(&mut tx).await?;
    // B10 (T-0247): a reader outside the circle gets no row of a private type: its used days, and its presence
    // alone, would tell the reason.
    let mut view = PrivateLeave::load(&mut tx).await?;
    let mut items = Vec::new();
    for leave_type in current_versions(&mut tx, as_of).await? {
        if leave_type.balance_rule != BalanceRule::None
            && view
                .shows(&mut tx, caller, employee_id, &leave_type.code)
                .await?
        {
            let mut balance = balance_of(&mut tx, &employee, &leave_type, as_of).await?;
            match leave_type.balance_rule {
                BalanceRule::Accrual => {
                    balance.breakdown =
                        Some(breakdown_of(&mut tx, &employee, &leave_type, as_of).await?);
                }
                BalanceRule::SickTiers => {
                    balance.tiers_left = Some(tiers_left(
                        leave_type.pay_tiers.as_deref().unwrap_or_default(),
                        balance.used_x100 + balance.pending_x100,
                    ));
                }
                BalanceRule::None => {}
            }
            items.push(balance);
        }
    }
    tx.commit().await?;
    Ok(BalanceList {
        employee_id,
        as_of: CivilDate::from_naive(as_of),
        items,
    })
}

/// Needs `leave.manage` on the employee. Only ACCRUAL types have adjustments. Audited.
pub async fn adjust(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &BalanceAdjustmentInput,
) -> Result<LeaveBalance, AppError> {
    if input.days_x100 == 0 || input.days_x100.abs() > MAX_ADJUSTMENT_X100 {
        return Err(AppError::validation(vec![field_error(
            "days_x100",
            "OUT_OF_RANGE",
        )]));
    }
    let today = leave.today();
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, LEAVE_MANAGE, employee_id).await?;
    ensure_setup(&mut tx).await?;
    let leave_type = if is_type_code(&input.leave_type_code) {
        current_versions(&mut tx, today)
            .await?
            .into_iter()
            .find(|t| t.code == input.leave_type_code)
    } else {
        None
    }
    .ok_or_else(|| AppError::validation(vec![field_error("leave_type_code", "NOT_FOUND")]))?;
    if leave_type.balance_rule != BalanceRule::Accrual {
        return Err(AppError::validation(vec![field_error(
            "leave_type_code",
            "NOT_ADJUSTABLE",
        )]));
    }
    sqlx::query(
        "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (tenant_id, employee_id, leave_type_code) \
         DO UPDATE SET adjustment_x100 = leave_balances.adjustment_x100 + EXCLUDED.adjustment_x100",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(&leave_type.code)
    .bind(input.days_x100)
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        if let sqlx::Error::Database(db_error) = &error
            && db_error.code().as_deref() == Some("23514")
        {
            return AppError::validation(vec![field_error("days_x100", "OUT_OF_RANGE")]);
        }
        query_failed("adjust balance")(error)
    })?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: BALANCE_ADJUST,
            entity_type: "employee",
            entity_id: Some(employee_id),
            before: None,
            after: Some(
                json!({ "leave_type_code": leave_type.code, "days_x100": input.days_x100 }),
            ),
        },
    )
    .await?;
    let mut balance = balance_of(&mut tx, &employee, &leave_type, today).await?;
    // B13 (T-0247): the right to adjust is not the circle of the type.
    let mut view = PrivateLeave::load(&mut tx).await?;
    balance.leave_type_code = view
        .shown(&mut tx, caller, employee_id, &balance.leave_type_code)
        .await?
        .to_owned();
    tx.commit().await?;
    Ok(balance)
}

/// The balance of one employee and type on `as_of`.
pub(crate) async fn balance_of(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    as_of: NaiveDate,
) -> Result<LeaveBalance, AppError> {
    balance_projected(tx, employee, leave_type, as_of, as_of).await
}

/// [`balance_of`] on `as_of` (pending, used and the carry-over cap of the service-year ends up to it), with the days of
/// an ACCRUAL type earned up to `accrue_to` (exclusive, never past the end of employment) instead: a request is checked
/// with `as_of` = its start and `accrue_to` = its last day, or the next service year's start for `FULL_YEAR` (T-0252
/// S2). Other rules read `as_of` only.
pub(crate) async fn balance_projected(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    as_of: NaiveDate,
    accrue_to: NaiveDate,
) -> Result<LeaveBalance, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let mut cap_days = 0;
    let mut sick_year = None;
    let (entitled, adjustment, used, pending, forfeited) = match leave_type.balance_rule {
        BalanceRule::Accrual => {
            let until = employee.end_date.map_or(as_of, |end| end.min(as_of));
            let earn_until = employee
                .end_date
                .map_or(accrue_to, |end| end.min(accrue_to));
            let held = if leave_type.code == ANNUAL_TYPE_CODE {
                crate::entitlements::held_of(tx, &[employee.id])
                    .await?
                    .remove(&employee.id)
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let schedule = schedule_of(employee, leave_type, &held);
            let accrued = schedule.accrued_x100(employee.hire_date, earn_until);
            let stored: Option<(i64, i64)> = sqlx::query_as(
                "SELECT adjustment_x100, used_x100 FROM leave_balances \
                 WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3",
            )
            .bind(tenant)
            .bind(employee.id)
            .bind(&leave_type.code)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read balance"))?;
            let (adjustment, used) = stored.unwrap_or_default();
            let pending = pending_x100(tx, employee.id, &leave_type.code).await?;
            let policy = years::policy_of(tx, &[employee.id]).await?;
            cap_days = policy.cap_days();
            let forfeited =
                forfeited_of(tx, employee, &leave_type.code, until, &schedule, &policy).await?;
            (accrued, adjustment, used, pending, forfeited)
        }
        BalanceRule::SickTiers => {
            let total = law::tiers_total(leave_type.pay_tiers.as_deref().unwrap_or_default());
            let stored = tiers::stored(tx, &[employee.id]).await?;
            let off = DaysOff::of(tx, &stored).await?;
            let of_type: Vec<&StoredLeave> = stored
                .iter()
                .filter(|one| one.code == leave_type.code)
                .collect();
            let year = tiers::year_use(&of_type, as_of, &off);
            sick_year = year.first.map(LeaveSickYear::from);
            (total * 100, 0, year.approved * 100, year.pending * 100, 0)
        }
        BalanceRule::None => (0, 0, 0, 0, 0),
    };
    Ok(LeaveBalance {
        leave_type_code: leave_type.code.clone(),
        balance_rule: leave_type.balance_rule,
        entitled_x100: entitled,
        adjustment_x100: adjustment,
        used_x100: used,
        pending_x100: pending,
        forfeited_x100: forfeited,
        available_x100: entitled + adjustment - used - pending - forfeited,
        not_counted: (forfeited > 0).then_some(LeaveNotCounted {
            days_x100: forfeited,
            reason: LeaveNotCountedReason::CarryOverCap,
            carry_over_max_days: cap_days,
        }),
        sick_year,
        breakdown: None,
        tiers_left: None,
    })
}

/// Days lapsed at the leave-year ends up to `until` ([`year_ends_of`]), on the employee's approved requests and stored
/// totals.
async fn forfeited_of(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    code: &str,
    until: NaiveDate,
    schedule: &RateSchedule,
    policy: &YearPolicy,
) -> Result<i64, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let approved: Vec<(NaiveDate, i32)> = sqlx::query_as(
        "SELECT start_date, days_x100 FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND status = 'APPROVED'",
    )
    .bind(tenant)
    .bind(employee.id)
    .bind(code)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read approved leave"))?;
    let approved: Vec<(NaiveDate, i64)> = approved
        .into_iter()
        .map(|(start, taken_x100)| (start, i64::from(taken_x100)))
        .collect();
    let stored: Option<(i64, i64)> = sqlx::query_as(
        "SELECT adjustment_x100, used_x100 FROM leave_balances \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3",
    )
    .bind(tenant)
    .bind(employee.id)
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read balance"))?;
    Ok(
        year_ends_of(employee, code, schedule, until, stored, &approved, policy)
            .iter()
            .map(|end| end.lapsed_x100)
            .sum(),
    )
}

/// [`LeaveBalanceBreakdown`] of an ACCRUAL balance on `as_of`: the same rows and rules as [`balance_of`].
async fn breakdown_of(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    as_of: NaiveDate,
) -> Result<LeaveBalanceBreakdown, AppError> {
    let held = if leave_type.code == ANNUAL_TYPE_CODE {
        crate::entitlements::held_of(tx, &[employee.id])
            .await?
            .remove(&employee.id)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let schedule = schedule_of(employee, leave_type, &held);
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let stored: Option<(i64, i64)> = sqlx::query_as(
        "SELECT adjustment_x100, used_x100 FROM leave_balances \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3",
    )
    .bind(tenant)
    .bind(employee.id)
    .bind(&leave_type.code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read balance"))?;
    let rows: Vec<(String, NaiveDate, i32)> = sqlx::query_as(
        "SELECT status, start_date, days_x100 FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND status IN ('APPROVED', 'PENDING') \
         UNION ALL SELECT 'PENDING', r.start_date, c.days_change_x100 FROM leave_changes c \
         JOIN leave_requests r ON r.tenant_id = c.tenant_id AND r.id = c.leave_request_id \
         WHERE c.tenant_id = $1 AND c.employee_id = $2 AND r.leave_type_code = $3 \
           AND c.status = 'PENDING' AND c.kind = 'EXTEND' AND r.status = 'APPROVED'",
    )
    .bind(tenant)
    .bind(employee.id)
    .bind(&leave_type.code)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read leave requests"))?;
    let (mut approved, mut pending) = (Vec::new(), Vec::new());
    for (status, start, taken_x100) in rows {
        if status == "APPROVED" {
            approved.push((start, i64::from(taken_x100)));
        } else {
            pending.push((start, i64::from(taken_x100)));
        }
    }
    let policy = years::policy_of(tx, &[employee.id]).await?;
    Ok(breakdown_from(
        employee,
        &leave_type.code,
        &schedule,
        as_of,
        stored,
        &approved,
        &pending,
        &policy,
    ))
}

/// [`breakdown_of`] over rows already read (`approved` / `pending` = (start, hundredths of a
/// day taken) of the employee's requests of the type; a half day takes 50, T-0253).
#[allow(clippy::too_many_arguments)]
fn breakdown_from(
    employee: &EmployeeFacts,
    code: &str,
    schedule: &RateSchedule,
    as_of: NaiveDate,
    stored: Option<(i64, i64)>,
    approved: &[(NaiveDate, i64)],
    pending: &[(NaiveDate, i64)],
    policy: &YearPolicy,
) -> LeaveBalanceBreakdown {
    let hire = employee.hire_date;
    let earn_cap = |day: NaiveDate| employee.end_date.map_or(day, |end| end.min(day));
    let until = earn_cap(as_of);
    let ends = year_ends_of(employee, code, schedule, until, stored, approved, policy);
    let (adjustment, used) = stored.unwrap_or_default();
    let explained: i64 = approved.iter().map(|(_, taken_x100)| *taken_x100).sum();
    let (year_start, opening) = ends
        .last()
        .map_or((hire, adjustment - (used - explained).max(0)), |end| {
            (end.date, end.held_x100 - end.lapsed_x100)
        });
    // Approved days the stored total never counted (approved under a version of the code without a balance, or
    // imported history; q674-1): the balance does not take them, so neither does the breakdown.
    let never_counted = (explained - used).max(0);
    // The next year end as `law::year_ends` cuts it: a written line after the start, else the year setting.
    let next = policy
        .recorded(employee.id, code)
        .range((
            std::ops::Bound::Excluded(year_start),
            std::ops::Bound::Unbounded,
        ))
        .next()
        .map_or_else(
            || policy.year_of(employee.id).next_start(hire, year_start),
            |(date, _)| *date,
        );
    let accrued = |day: NaiveDate| schedule.accrued_x100(hire, day);
    let sum = |rows: &[(NaiveDate, i64)], keep: &dyn Fn(NaiveDate) -> bool| -> i64 {
        rows.iter()
            .filter(|(start, _)| keep(*start))
            .map(|(_, taken_x100)| *taken_x100)
            .sum()
    };
    let this_year = |start: NaiveDate| start >= year_start && start < next;
    let projected = opening + accrued(earn_cap(next))
        - accrued(year_start)
        - sum(approved, &this_year)
        - sum(pending, &this_year);
    let ends_first = employee.end_date.is_some_and(|end| end < next);
    let cap = policy.rule.cap_x100();
    LeaveBalanceBreakdown {
        year_start: CivilDate::from_naive(year_start),
        year_last_day: CivilDate::from_naive(next.pred_opt().unwrap_or(next)),
        opening_x100: opening + never_counted,
        earned_x100: accrued(until) - accrued(year_start),
        // Before the hire date (q674-2) no year counts them, so they are taken here.
        taken_x100: sum(approved, &|start| {
            start <= as_of && (start >= year_start || start < hire)
        }),
        booked_x100: sum(approved, &|start| start > as_of),
        booked_next_year_x100: sum(approved, &|start| start > as_of && start >= next),
        projected_year_end_x100: projected,
        // A year end already written (or corrected) keeps its lapse (q674-3).
        projected_lapse_x100: match policy.recorded(employee.id, code).get(&next) {
            Some(lapsed) => *lapsed,
            None if ends_first || projected <= cap => 0,
            None => projected - cap,
        },
    }
}

/// What is left of each pay tier after `consumed_x100` days, filled tier by tier.
fn tiers_left(tiers: &[law::PayTier], consumed_x100: i64) -> Vec<LeaveTierLeft> {
    let mut consumed = consumed_x100.max(0);
    tiers
        .iter()
        .map(|tier| {
            let size = i64::from(tier.days) * 100;
            let taken = consumed.min(size);
            consumed -= taken;
            LeaveTierLeft {
                pay_bp: tier.pay_bp,
                days: tier.days,
                left_x100: size - taken,
            }
        })
        .collect()
}

/// Every leave-year end of an ACCRUAL balance up to `until` (T-0252 S3, [`law::year_ends`]): the employee's year (his
/// own or the company's), the company's year-end rule, and the year ends already written. Approved requests count in
/// the leave year they start in; used days that no approved request explains (imported history) count at the hire
/// date, together with the adjustments (`stored` = adjustment, used).
fn year_ends_of(
    employee: &EmployeeFacts,
    code: &str,
    schedule: &RateSchedule,
    until: NaiveDate,
    stored: Option<(i64, i64)>,
    approved: &[(NaiveDate, i64)],
    policy: &YearPolicy,
) -> Vec<law::YearEnd> {
    year_ends_in_of(
        employee,
        code,
        schedule,
        until,
        stored,
        approved,
        policy,
        DayUnit::Hundredths,
    )
}

/// [`year_ends_of`] counted in `unit` ([`law::year_ends_in`]).
#[allow(clippy::too_many_arguments)]
fn year_ends_in_of(
    employee: &EmployeeFacts,
    code: &str,
    schedule: &RateSchedule,
    until: NaiveDate,
    stored: Option<(i64, i64)>,
    approved: &[(NaiveDate, i64)],
    policy: &YearPolicy,
    unit: DayUnit,
) -> Vec<law::YearEnd> {
    let (adjustment, used) = stored.unwrap_or_default();
    let explained: i64 = approved.iter().map(|(_, taken_x100)| *taken_x100).sum();
    law::year_ends_in(
        &law::YearEndInput {
            hire_date: employee.hire_date,
            until,
            schedule,
            year: policy.year_of(employee.id),
            cap_x100: policy.rule.cap_x100(),
            opening_x100: adjustment - (used - explained).max(0),
            approved,
        },
        &policy.recorded(employee.id, code),
        unit,
    )
}

/// The passed year ends (up to `today`, or the end of employment) of the ACCRUAL `types` of `employees` that have no
/// written line yet, for the daily job ([`years::record_year_ends`]). Reads in a fixed number of statements.
pub(crate) async fn year_ends_due(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    types: &[LeaveType],
    today: NaiveDate,
    from: Option<NaiveDate>,
) -> Result<YearEndsDue, AppError> {
    use std::collections::HashMap;

    let types: Vec<&LeaveType> = types
        .iter()
        .filter(|t| t.balance_rule == BalanceRule::Accrual)
        .collect();
    let mut out = YearEndsDue::default();
    if employees.is_empty() || types.is_empty() {
        return Ok(out);
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let codes: Vec<String> = types.iter().map(|t| t.code.clone()).collect();
    let stored: Vec<(Uuid, String, i64, i64)> = sqlx::query_as(
        "SELECT employee_id, leave_type_code, adjustment_x100, used_x100 FROM leave_balances \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND leave_type_code = ANY($3)",
    )
    .bind(tenant)
    .bind(&ids)
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read balances"))?;
    let stored: HashMap<(Uuid, String), (i64, i64)> = stored
        .into_iter()
        .map(|(employee, code, adjustment, used)| ((employee, code), (adjustment, used)))
        .collect();
    let requests: Vec<(Uuid, String, String, NaiveDate, i32)> = sqlx::query_as(
        "SELECT employee_id, leave_type_code, status, start_date, days_x100 FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND leave_type_code = ANY($3) \
           AND status IN ('APPROVED', 'PENDING')",
    )
    .bind(tenant)
    .bind(&ids)
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read approved leave"))?;
    let mut by_key: HashMap<(Uuid, String), Vec<(NaiveDate, i64)>> = HashMap::new();
    // The earliest start of a PENDING request per balance: a year end after it is not written yet (a line is final,
    // and the request may still be approved and count in that year; review q669-1).
    let mut first_pending: HashMap<(Uuid, String), NaiveDate> = HashMap::new();
    for (employee, code, status, start, taken_x100) in requests {
        if status == "PENDING" {
            let first = first_pending.entry((employee, code)).or_insert(start);
            *first = (*first).min(start);
        } else {
            by_key
                .entry((employee, code))
                .or_default()
                .push((start, i64::from(taken_x100)));
        }
    }
    let held = if types.iter().any(|t| t.code == ANNUAL_TYPE_CODE) {
        crate::entitlements::held_of(tx, &ids).await?
    } else {
        HashMap::new()
    };
    let policy = years::policy_of(tx, &ids).await?;
    let none: Vec<(NaiveDate, i64)> = Vec::new();
    let no_rows: Vec<HeldEntitlement> = Vec::new();
    for employee in employees {
        let until = employee.end_date.map_or(today, |end| end.min(today));
        for leave_type in &types {
            let held: &[HeldEntitlement] = if leave_type.code == ANNUAL_TYPE_CODE {
                held.get(&employee.id).unwrap_or(&no_rows)
            } else {
                &[]
            };
            let schedule = schedule_of(employee, leave_type, held);
            let key = (employee.id, leave_type.code.clone());
            let recorded = policy.recorded(employee.id, &leave_type.code);
            for end in year_ends_of(
                employee,
                &leave_type.code,
                &schedule,
                until,
                stored.get(&key).copied(),
                by_key.get(&key).unwrap_or(&none),
                &policy,
            ) {
                // Year ends before the job's first day stay live (q669-2): a line is written only for a year end that
                // passes while the job runs.
                if from.is_some_and(|from| end.date < from) || recorded.contains_key(&end.date) {
                    continue;
                }
                // Waits for a PENDING request that starts before it (q669-1), at most STALE_PENDING_DAYS after it
                // (q669-8): then the line is written without it. If the request is approved later it counts in the year
                // it starts in and its approval corrects the line (`years::approved_late`, q681-1).
                let waits = first_pending
                    .get(&key)
                    .is_some_and(|first| *first < end.date);
                if waits {
                    if (today - end.date).num_days() <= STALE_PENDING_DAYS {
                        out.waiting += 1;
                        break;
                    }
                    out.stale += 1;
                }
                out.due.push(DueYearEnd {
                    employee_id: employee.id,
                    code: leave_type.code.clone(),
                    year_end: end,
                    rule: policy.rule,
                });
            }
        }
    }
    Ok(out)
}

/// q681-1: the written year ends of `employee`'s `leave_type` balance whose lapse goes down once `request` (start, hundredths of a day
/// it takes now, and before: 0 for a new one, more for one that was extended, T-0153),
/// approved in this transaction (already APPROVED and in `used_x100`), counts in its leave year. Computed as the balance
/// computes (the same rows, [`law::year_ends`]): once without the request, then, written year end by written year end
/// after its start, with it and the lapses lowered so far; each lapse goes down by what the balance held less at that
/// year end, never below 0. Year ends not written yet are recomputed by the balance itself. Oldest first.
pub(crate) async fn lapses_after_late_approval(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    request: (NaiveDate, i64, i64),
    today: NaiveDate,
) -> Result<Vec<years::LateLapse>, AppError> {
    let (start, taken_x100, before_x100) = request;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let held = if leave_type.code == ANNUAL_TYPE_CODE {
        crate::entitlements::held_of(tx, &[employee.id])
            .await?
            .remove(&employee.id)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let schedule = schedule_of(employee, leave_type, &held);
    let stored: Option<(i64, i64)> = sqlx::query_as(
        "SELECT adjustment_x100, used_x100 FROM leave_balances \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3",
    )
    .bind(tenant)
    .bind(employee.id)
    .bind(&leave_type.code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read balance"))?;
    let approved: Vec<(NaiveDate, i32)> = sqlx::query_as(
        "SELECT start_date, days_x100 FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND status = 'APPROVED'",
    )
    .bind(tenant)
    .bind(employee.id)
    .bind(&leave_type.code)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read approved leave"))?;
    let with: Vec<(NaiveDate, i64)> = approved
        .into_iter()
        .map(|(start, taken_x100)| (start, i64::from(taken_x100)))
        .collect();
    // The same balance before the approval: the request out of the approved rows and of the stored total.
    let mut without = with.clone();
    if let Some(index) = without.iter().position(|row| *row == (start, taken_x100)) {
        without.remove(index);
        if before_x100 > 0 {
            without.push((start, before_x100));
        }
    }
    let stored_without =
        stored.map(|(adjustment, used)| (adjustment, used - (taken_x100 - before_x100)));
    let policy = years::policy_of(tx, &[employee.id]).await?;
    let recorded = policy.recorded(employee.id, &leave_type.code);
    // Up to the last written year end at least (they are passed year ends; the database clock decides `today` here).
    let until = employee.end_date.map_or(today, |end| end.min(today)).max(
        recorded
            .keys()
            .next_back()
            .copied()
            .unwrap_or(NaiveDate::MIN),
    );
    let ends = |approved: &[(NaiveDate, i64)],
                stored: Option<(i64, i64)>,
                recorded: &std::collections::BTreeMap<NaiveDate, i64>| {
        let (adjustment, used) = stored.unwrap_or_default();
        let explained: i64 = approved.iter().map(|(_, taken_x100)| *taken_x100).sum();
        law::year_ends(
            &law::YearEndInput {
                hire_date: employee.hire_date,
                until,
                schedule: &schedule,
                year: policy.year_of(employee.id),
                cap_x100: policy.rule.cap_x100(),
                opening_x100: adjustment - (used - explained).max(0),
                approved,
            },
            recorded,
        )
    };
    let held_before: std::collections::BTreeMap<NaiveDate, i64> =
        ends(without.as_slice(), stored_without, &recorded)
            .into_iter()
            .map(|end| (end.date, end.held_x100))
            .collect();
    let mut lowered = recorded.clone();
    let mut out = Vec::new();
    for (&year_end, &before) in
        recorded.range((std::ops::Bound::Excluded(start), std::ops::Bound::Unbounded))
    {
        let held_after = ends(with.as_slice(), stored, &lowered)
            .into_iter()
            .find(|end| end.date == year_end)
            .map(|end| end.held_x100);
        let (Some(held_after), Some(held_before)) = (held_after, held_before.get(&year_end)) else {
            continue;
        };
        let lapsed = (before - (held_before - held_after).max(0)).max(0);
        if lapsed < before {
            lowered.insert(year_end, lapsed);
            out.push(years::LateLapse {
                year_end,
                before_x100: before,
                lapsed_x100: lapsed,
            });
        }
    }
    Ok(out)
}

/// A PENDING request holds back the year ends after its start for at most this many days (q669-8).
pub(crate) const STALE_PENDING_DAYS: i64 = 60;

/// What [`year_ends_due`] found: the lines to write, the balances waiting for a PENDING request, and the year ends
/// written although one still waits (older than [`STALE_PENDING_DAYS`]).
#[derive(Default)]
pub(crate) struct YearEndsDue {
    pub(crate) due: Vec<DueYearEnd>,
    pub(crate) waiting: usize,
    pub(crate) stale: usize,
}

/// One leave request as the batched balance reads it: (employee, type code, status, start, hundredths of a day).
type RequestRow = (Uuid, String, String, NaiveDate, i32);
/// (status, start, hundredths of a day) of one request, as [`balance_from_rows`] reads it.
type DayRow<'a> = (&'a str, NaiveDate, i64);

/// The balances of MANY employees × types on `as_of` in a fixed number of statements (card T-0156:
/// the reports and the end-of-service liability called [`balance_of`] once per employee × type,
/// about 7 statements each). The rules are those of [`balance_of`], applied to the same rows read
/// in one go; `leave_db.rs::batched_balances_equal_the_per_employee_balance` compares both for
/// many employees, types, adjustments, carry-over and sick years. Every type of `types` is
/// returned for every employee, in the order of `types` (as the per-employee loop did).
pub(crate) async fn balances_of(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    types: &[LeaveType],
    as_of: NaiveDate,
) -> Result<std::collections::HashMap<Uuid, Vec<LeaveBalance>>, AppError> {
    let held = if types.iter().any(|t| t.code == ANNUAL_TYPE_CODE) {
        let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
        crate::entitlements::held_of(tx, &ids).await?
    } else {
        std::collections::HashMap::new()
    };
    balances_with(tx, employees, types, as_of, &held).await
}

/// [`balances_of`] with the annual entitlement rows given (`held`, per employee; none = the type version): the
/// recalculation compares the balances before and after its changes with it (T-0252 S1).
pub(crate) async fn balances_with(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    types: &[LeaveType],
    as_of: NaiveDate,
    held: &std::collections::HashMap<Uuid, Vec<HeldEntitlement>>,
) -> Result<std::collections::HashMap<Uuid, Vec<LeaveBalance>>, AppError> {
    balances_in(tx, employees, types, as_of, held, None).await
}

/// The available days of ONE ACCRUAL type for many employees on `as_of`, both ways: `.0` = `available_x100` exactly
/// as [`balances_of`] gives it, `.1` = the same balance counted in [`DayUnit::Exact`] (1/36500 of a day) from the
/// same rows in the same pass (T-0152 S2: the leave encashment of a settlement is paid on the exact days).
pub(crate) async fn available_exact_of(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    leave_type: &LeaveType,
    as_of: NaiveDate,
) -> Result<std::collections::HashMap<Uuid, (i64, i64)>, AppError> {
    let held = if leave_type.code == ANNUAL_TYPE_CODE {
        let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
        crate::entitlements::held_of(tx, &ids).await?
    } else {
        std::collections::HashMap::new()
    };
    let mut exact = std::collections::HashMap::with_capacity(employees.len());
    let balances = balances_in(
        tx,
        employees,
        std::slice::from_ref(leave_type),
        as_of,
        &held,
        Some(&mut exact),
    )
    .await?;
    Ok(balances
        .into_iter()
        .filter_map(|(employee, items)| {
            let x100 = items.first()?.available_x100;
            Some((employee, (x100, *exact.get(&employee)?)))
        })
        .collect())
}

/// [`balances_with`]; with `exact`, the available days of every ACCRUAL balance are also counted in
/// [`DayUnit::Exact`] and put there per employee (the caller asks for one type).
async fn balances_in(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    types: &[LeaveType],
    as_of: NaiveDate,
    held: &std::collections::HashMap<Uuid, Vec<HeldEntitlement>>,
    mut exact: Option<&mut std::collections::HashMap<Uuid, i64>>,
) -> Result<std::collections::HashMap<Uuid, Vec<LeaveBalance>>, AppError> {
    use std::collections::HashMap;

    let mut out: HashMap<Uuid, Vec<LeaveBalance>> = HashMap::with_capacity(employees.len());
    if employees.is_empty() || types.is_empty() {
        for employee in employees {
            out.insert(employee.id, Vec::new());
        }
        return Ok(out);
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let codes: Vec<String> = types.iter().map(|t| t.code.clone()).collect();
    let stored: Vec<(Uuid, String, i64, i64)> = sqlx::query_as(
        "SELECT employee_id, leave_type_code, adjustment_x100, used_x100 FROM leave_balances \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND leave_type_code = ANY($3)",
    )
    .bind(tenant)
    .bind(&ids)
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read balances"))?;
    let stored: HashMap<(Uuid, String), (i64, i64)> = stored
        .into_iter()
        .map(|(employee, code, adjustment, used)| ((employee, code), (adjustment, used)))
        .collect();
    let requests: Vec<RequestRow> = sqlx::query_as(
        "SELECT employee_id, leave_type_code, status, start_date, days_x100 FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND leave_type_code = ANY($3) \
           AND status IN ('PENDING', 'APPROVED') \
         UNION ALL SELECT r.employee_id, r.leave_type_code, 'PENDING', r.start_date, c.days_change_x100 FROM leave_changes c \
         JOIN leave_requests r ON r.tenant_id = c.tenant_id AND r.id = c.leave_request_id \
         WHERE c.tenant_id = $1 AND c.employee_id = ANY($2) AND r.leave_type_code = ANY($3) \
           AND c.status = 'PENDING' AND c.kind = 'EXTEND' AND r.status = 'APPROVED'",
    )
    .bind(tenant)
    .bind(&ids)
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read leave requests"))?;
    let mut by_key: HashMap<(Uuid, &str), Vec<DayRow<'_>>> = HashMap::new();
    for (employee, code, status, start, taken_x100) in &requests {
        by_key.entry((*employee, code.as_str())).or_default().push((
            status.as_str(),
            *start,
            i64::from(*taken_x100),
        ));
    }
    // The leave years, the year-end rule and the written year ends are read once for all (balance_of reads them per
    // ACCRUAL balance, same transaction).
    let policy = if types.iter().any(|t| t.balance_rule == BalanceRule::Accrual) {
        Some(years::policy_of(tx, &ids).await?)
    } else {
        None
    };
    let with_tiers = types
        .iter()
        .any(|t| t.balance_rule == BalanceRule::SickTiers);
    let sick = if with_tiers {
        tiers::stored(tx, &ids).await?
    } else {
        Vec::new()
    };
    let off = DaysOff::of(tx, &sick).await?;
    let mut tiered: HashMap<(Uuid, &str), Vec<&StoredLeave>> = HashMap::new();
    for one in &sick {
        let key = (one.employee_id, one.code.as_str());
        tiered.entry(key).or_default().push(one);
    }
    let none: Vec<DayRow<'_>> = Vec::new();
    let no_rows: Vec<HeldEntitlement> = Vec::new();
    for employee in employees {
        let rows_held = held.get(&employee.id).unwrap_or(&no_rows);
        let mut items = Vec::with_capacity(types.len());
        for leave_type in types {
            let rows = by_key
                .get(&(employee.id, leave_type.code.as_str()))
                .unwrap_or(&none);
            let stored = stored.get(&(employee.id, leave_type.code.clone())).copied();
            let year = tiered
                .get(&(employee.id, leave_type.code.as_str()))
                .map_or_else(YearUse::default, |of_type| {
                    tiers::year_use(of_type, as_of, &off)
                });
            if let Some(exact) = exact.as_deref_mut()
                && leave_type.balance_rule == BalanceRule::Accrual
            {
                let (entitled, adjustment, used, pending, forfeited) = accrual_figures(
                    employee,
                    leave_type,
                    as_of,
                    stored,
                    rows,
                    policy.as_ref(),
                    rows_held,
                    DayUnit::Exact,
                );
                exact.insert(
                    employee.id,
                    entitled + adjustment - used - pending - forfeited,
                );
            }
            items.push(balance_from_rows(
                employee,
                leave_type,
                as_of,
                stored,
                rows,
                year,
                policy.as_ref(),
                rows_held,
            ));
        }
        out.insert(employee.id, items);
    }
    Ok(out)
}

/// [`balance_of`] over rows already read: `stored` = (adjustment, used) of `leave_balances`,
/// `rows` = (status, start, hundredths of a day) of the employee's PENDING / APPROVED requests of the type, `year` = his
/// sick year when the type has tiers, `policy` = the leave years and year-end rule (read when a type is ACCRUAL),
/// `held` = his annual entitlement rows (read for the annual type only).
#[allow(clippy::too_many_arguments)]
fn balance_from_rows(
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    as_of: NaiveDate,
    stored: Option<(i64, i64)>,
    rows: &[(&str, NaiveDate, i64)],
    year: YearUse,
    policy: Option<&YearPolicy>,
    held: &[HeldEntitlement],
) -> LeaveBalance {
    let mut cap_days = 0;
    let mut sick_year = None;
    let (entitled, adjustment, used, pending, forfeited) = match leave_type.balance_rule {
        BalanceRule::Accrual => {
            if let Some(policy) = policy {
                cap_days = policy.cap_days();
            }
            accrual_figures(
                employee,
                leave_type,
                as_of,
                stored,
                rows,
                policy,
                held,
                DayUnit::Hundredths,
            )
        }
        BalanceRule::SickTiers => {
            let total = law::tiers_total(leave_type.pay_tiers.as_deref().unwrap_or_default());
            sick_year = year.first.map(LeaveSickYear::from);
            (total * 100, 0, year.approved * 100, year.pending * 100, 0)
        }
        BalanceRule::None => (0, 0, 0, 0, 0),
    };
    LeaveBalance {
        leave_type_code: leave_type.code.clone(),
        balance_rule: leave_type.balance_rule,
        entitled_x100: entitled,
        adjustment_x100: adjustment,
        used_x100: used,
        pending_x100: pending,
        forfeited_x100: forfeited,
        available_x100: entitled + adjustment - used - pending - forfeited,
        not_counted: (forfeited > 0).then_some(LeaveNotCounted {
            days_x100: forfeited,
            reason: LeaveNotCountedReason::CarryOverCap,
            carry_over_max_days: cap_days,
        }),
        sick_year,
        breakdown: None,
        tiers_left: None,
    }
}

/// The five figures of an ACCRUAL balance over rows already read, counted in `unit`: (entitled, adjustment, used,
/// pending, forfeited); available = entitled + adjustment − used − pending − forfeited. One implementation for the
/// balance everybody sees ([`DayUnit::Hundredths`]) and for the exact days a settlement pays ([`DayUnit::Exact`]),
/// so the two cannot drift apart: the stored hundredths (adjustment, used, requests, written year ends) are the
/// same numbers in both, only the accrual keeps or drops its fraction.
#[allow(clippy::too_many_arguments)]
fn accrual_figures(
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    as_of: NaiveDate,
    stored: Option<(i64, i64)>,
    rows: &[(&str, NaiveDate, i64)],
    policy: Option<&YearPolicy>,
    held: &[HeldEntitlement],
    unit: DayUnit,
) -> (i64, i64, i64, i64, i64) {
    let scale = unit.per_hundredth();
    let until = employee.end_date.map_or(as_of, |end| end.min(as_of));
    let held: &[HeldEntitlement] = if leave_type.code == ANNUAL_TYPE_CODE {
        held
    } else {
        &[]
    };
    let schedule = schedule_of(employee, leave_type, held);
    let accrued = schedule.accrued_in(unit, employee.hire_date, until);
    let (adjustment, used) = stored.unwrap_or_default();
    let pending: i64 = rows
        .iter()
        .filter(|(s, _, _)| *s == "PENDING")
        .map(|(_, _, taken_x100)| *taken_x100)
        .sum();
    // forfeited_of, on the same rows.
    let approved: Vec<(NaiveDate, i64)> = rows
        .iter()
        .filter(|(s, _, _)| *s == "APPROVED")
        .map(|(_, start, taken_x100)| (*start, *taken_x100))
        .collect();
    let forfeited = policy.map_or(0, |policy| {
        year_ends_in_of(
            employee,
            &leave_type.code,
            &schedule,
            until,
            stored,
            &approved,
            policy,
            unit,
        )
        .iter()
        .map(|end| end.lapsed_x100)
        .sum()
    });
    (
        accrued,
        adjustment * scale,
        used * scale,
        pending * scale,
        forfeited,
    )
}

/// What the employee's PENDING requests of `code` take together, in hundredths of a day (a half day takes 50), with the
/// days a waiting extension of an approved leave would add (T-0153). The three readers of this file add them alike.
async fn pending_x100(tx: &mut TenantTx, employee_id: Uuid, code: &str) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT coalesce(sum(taken), 0)::bigint FROM ( \
         SELECT days_x100 AS taken FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND status = 'PENDING' \
         UNION ALL SELECT c.days_change_x100 FROM leave_changes c \
         JOIN leave_requests r ON r.tenant_id = c.tenant_id AND r.id = c.leave_request_id \
         WHERE c.tenant_id = $1 AND c.employee_id = $2 AND r.leave_type_code = $3 \
           AND c.status = 'PENDING' AND c.kind = 'EXTEND' AND r.status = 'APPROVED') AS waiting",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(code)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("sum pending leave days"))
}

/// The accrual terms of an ACCRUAL type version.
pub(crate) fn accrual_of(leave_type: &LeaveType) -> law::Accrual {
    law::Accrual {
        per_year: leave_type.annual_days.unwrap_or_default(),
        per_year_after: leave_type.annual_days_after.unwrap_or_default(),
        threshold_years: leave_type.threshold_years.unwrap_or(1),
    }
}

/// The days a year the employee earns on every day of his service: his entitlement rows (`held`, the annual type
/// only), else the type version.
fn schedule_of(
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    held: &[HeldEntitlement],
) -> RateSchedule {
    RateSchedule::of_entitlements(employee.hire_date, accrual_of(leave_type), held)
}
