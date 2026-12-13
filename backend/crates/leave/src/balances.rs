//! Balances per employee (card T-0118 D2, D3, D5), in hundredths of a day:
//! - ACCRUAL (annual): entitled = accrued from the hire date to `as_of` (or the end date);
//!   available = entitled + adjustments − used − pending;
//! - SICK_TIERS (sick): entitled = the tier total; used / pending = sick days that start in the
//!   365 days up to `as_of`.
//!
//! `used` of ACCRUAL types is the stored total of APPROVED requests (written by the decision job),
//! `pending` is computed from PENDING requests.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Days, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::law::{self, BalanceRule};
use crate::types::{LeaveType, current_versions};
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
    /// Days lost at past service-year ends above the company's carry-over cap (ACCRUAL only).
    pub forfeited_x100: i64,
    /// entitled + adjustment − used − pending − forfeited (may be negative after a correction).
    pub available_x100: i64,
    /// Why `available` is lower than entitled + adjustment − used − pending (T-0140, UAT L12);
    /// null when every day counts.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub not_counted: Option<LeaveNotCounted>,
}

/// Days of a balance that are not counted, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveNotCounted {
    /// Hundredths of a day (= `forfeited_x100`), > 0.
    pub days_x100: i64,
    pub reason: LeaveNotCountedReason,
    /// The company's carry-over cap (setting `leave.annual_carry_over_max_days`).
    pub carry_over_max_days: i32,
}

/// CARRY_OVER_CAP = lost at past service-year ends above the company's carry-over cap.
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
    let mut items = Vec::new();
    for leave_type in current_versions(&mut tx, as_of).await? {
        if leave_type.balance_rule != BalanceRule::None {
            items.push(balance_of(&mut tx, &employee, &leave_type, as_of).await?);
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
    let balance = balance_of(&mut tx, &employee, &leave_type, today).await?;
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
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let mut cap_days = 0;
    let (entitled, adjustment, used, pending, forfeited) = match leave_type.balance_rule {
        BalanceRule::Accrual => {
            let until = employee.end_date.map_or(as_of, |end| end.min(as_of));
            let accrual = law::Accrual {
                per_year: leave_type.annual_days.unwrap_or_default(),
                per_year_after: leave_type.annual_days_after.unwrap_or_default(),
                threshold_years: leave_type.threshold_years.unwrap_or(1),
            };
            let accrued = law::accrued_x100(
                employee.hire_date,
                until,
                accrual.per_year,
                accrual.per_year_after,
                accrual.threshold_years,
            );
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
            let pending =
                days_with_status(tx, employee.id, &leave_type.code, "PENDING", None).await?;
            let (forfeited, cap) =
                forfeited_of(tx, employee, &leave_type.code, until, accrual).await?;
            cap_days = cap;
            (accrued, adjustment, used, pending * 100, forfeited)
        }
        BalanceRule::SickTiers => {
            let total = law::tiers_total(leave_type.pay_tiers.as_deref().unwrap_or_default());
            let window = sick_window(as_of);
            let used =
                days_with_status(tx, employee.id, &leave_type.code, "APPROVED", Some(window))
                    .await?;
            let pending =
                days_with_status(tx, employee.id, &leave_type.code, "PENDING", Some(window))
                    .await?;
            (total * 100, 0, used * 100, pending * 100, 0)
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
    })
}

/// Days lost to the company's carry-over cap (setting `leave.annual_carry_over_max_days`, card
/// T-0118b) at the end of each completed service year up to `until`. Approved requests count in
/// the service year they start in; used days that no approved request explains (imported history)
/// count at the hire date, together with the adjustments.
async fn forfeited_of(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    code: &str,
    until: NaiveDate,
    accrual: law::Accrual,
) -> Result<(i64, i32), AppError> {
    let settings = tenancy::current_settings(tx).await?;
    let cap_days = i32::try_from(settings.annual_carry_over_max_days).unwrap_or(i32::MAX);
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let approved: Vec<(NaiveDate, i32)> = sqlx::query_as(
        "SELECT start_date, days FROM leave_requests \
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
        .map(|(start, days)| (start, i64::from(days)))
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
    let (adjustment, used) = stored.unwrap_or_default();
    let explained: i64 = approved.iter().map(|(_, days)| days * 100).sum();
    let opening = adjustment - (used - explained).max(0);
    let forfeited = law::forfeited_x100(
        employee.hire_date,
        until,
        accrual,
        i64::from(settings.annual_carry_over_max_days) * 100,
        opening,
        &approved,
    );
    Ok((forfeited, cap_days))
}

/// One leave request as the batched balance reads it: (employee, type code, status, start, days).
type RequestRow = (Uuid, String, String, NaiveDate, i32);
/// (status, start, days) of one request, as [`balance_from_rows`] reads it.
type DayRow<'a> = (&'a str, NaiveDate, i64);

/// The balances of MANY employees × types on `as_of` in a fixed number of statements (card T-0156:
/// the reports and the end-of-service liability called [`balance_of`] once per employee × type,
/// about 7 statements each). The rules are those of [`balance_of`], applied to the same rows read
/// in one go; `leave_db.rs::batched_balances_equal_the_per_employee_balance` compares both for
/// many employees, types, adjustments, carry-over and sick windows. Every type of `types` is
/// returned for every employee, in the order of `types` (as the per-employee loop did).
pub(crate) async fn balances_of(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    types: &[LeaveType],
    as_of: NaiveDate,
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
        "SELECT employee_id, leave_type_code, status, start_date, days FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND leave_type_code = ANY($3) \
           AND status IN ('PENDING', 'APPROVED')",
    )
    .bind(tenant)
    .bind(&ids)
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read leave requests"))?;
    let mut by_key: HashMap<(Uuid, &str), Vec<DayRow<'_>>> = HashMap::new();
    for (employee, code, status, start, days) in &requests {
        by_key.entry((*employee, code.as_str())).or_default().push((
            status.as_str(),
            *start,
            i64::from(*days),
        ));
    }
    // The settings are read once (balance_of reads them per ACCRUAL balance, same transaction).
    let carry_over_max_days = if types.iter().any(|t| t.balance_rule == BalanceRule::Accrual) {
        Some(
            tenancy::current_settings(tx)
                .await?
                .annual_carry_over_max_days,
        )
    } else {
        None
    };
    let none: Vec<DayRow<'_>> = Vec::new();
    for employee in employees {
        let mut items = Vec::with_capacity(types.len());
        for leave_type in types {
            let rows = by_key
                .get(&(employee.id, leave_type.code.as_str()))
                .unwrap_or(&none);
            let stored = stored.get(&(employee.id, leave_type.code.clone())).copied();
            items.push(balance_from_rows(
                employee,
                leave_type,
                as_of,
                stored,
                rows,
                carry_over_max_days,
            ));
        }
        out.insert(employee.id, items);
    }
    Ok(out)
}

/// [`balance_of`] over rows already read: `stored` = (adjustment, used) of `leave_balances`,
/// `rows` = (status, start, days) of the employee's PENDING / APPROVED requests of the type.
fn balance_from_rows(
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    as_of: NaiveDate,
    stored: Option<(i64, i64)>,
    rows: &[(&str, NaiveDate, i64)],
    carry_over_max_days: Option<u32>,
) -> LeaveBalance {
    let sum = |status: &str, window: Option<(NaiveDate, NaiveDate)>| -> i64 {
        rows.iter()
            .filter(|(s, start, _)| {
                *s == status && window.is_none_or(|(from, to)| *start >= from && *start <= to)
            })
            .map(|(_, _, days)| *days)
            .sum()
    };
    let mut cap_days = 0;
    let (entitled, adjustment, used, pending, forfeited) = match leave_type.balance_rule {
        BalanceRule::Accrual => {
            let until = employee.end_date.map_or(as_of, |end| end.min(as_of));
            let accrual = law::Accrual {
                per_year: leave_type.annual_days.unwrap_or_default(),
                per_year_after: leave_type.annual_days_after.unwrap_or_default(),
                threshold_years: leave_type.threshold_years.unwrap_or(1),
            };
            let accrued = law::accrued_x100(
                employee.hire_date,
                until,
                accrual.per_year,
                accrual.per_year_after,
                accrual.threshold_years,
            );
            let (adjustment, used) = stored.unwrap_or_default();
            let pending = sum("PENDING", None);
            // forfeited_of, on the same rows.
            let max_days = carry_over_max_days.unwrap_or_default();
            cap_days = i32::try_from(max_days).unwrap_or(i32::MAX);
            let approved: Vec<(NaiveDate, i64)> = rows
                .iter()
                .filter(|(s, _, _)| *s == "APPROVED")
                .map(|(_, start, days)| (*start, *days))
                .collect();
            let explained: i64 = approved.iter().map(|(_, days)| days * 100).sum();
            let opening = adjustment - (used - explained).max(0);
            let forfeited = law::forfeited_x100(
                employee.hire_date,
                until,
                accrual,
                i64::from(max_days) * 100,
                opening,
                &approved,
            );
            (accrued, adjustment, used, pending * 100, forfeited)
        }
        BalanceRule::SickTiers => {
            let total = law::tiers_total(leave_type.pay_tiers.as_deref().unwrap_or_default());
            let window = sick_window(as_of);
            let used = sum("APPROVED", Some(window));
            let pending = sum("PENDING", Some(window));
            (total * 100, 0, used * 100, pending * 100, 0)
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
    }
}

/// The sick window ending on `on` (inclusive): the 365 days up to it.
pub(crate) fn sick_window(on: NaiveDate) -> (NaiveDate, NaiveDate) {
    let days = u64::try_from(law::SICK_WINDOW_DAYS - 1).unwrap_or(0);
    (on.checked_sub_days(Days::new(days)).unwrap_or(on), on)
}

/// Sum of the counted days of the employee's requests of `code` with `status`, optionally only
/// those that start inside `window`.
pub(crate) async fn days_with_status(
    tx: &mut TenantTx,
    employee_id: Uuid,
    code: &str,
    status: &str,
    window: Option<(NaiveDate, NaiveDate)>,
) -> Result<i64, AppError> {
    let (from, to) = window.unzip();
    sqlx::query_scalar(
        "SELECT coalesce(sum(days), 0)::bigint FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND status = $4 \
           AND ($5::date IS NULL OR start_date BETWEEN $5 AND $6)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(code)
    .bind(status)
    .bind(from)
    .bind(to)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("sum leave days"))
}
