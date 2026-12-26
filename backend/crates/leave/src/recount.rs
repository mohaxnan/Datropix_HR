//! A changed public holiday and the leave requests on its days (T-0254 S4).
//!
//! The days of a request are stored at submit (`days`, `counted_dates`, T-0254 S2). When a CONFIRMED holiday is
//! added, edited (dates, scope, status) or deleted, the requests of a type counted in WORKING days that overlap its
//! old or new days are counted again with the employee's own schedule and holidays ([`crate::counting`]):
//! - PENDING: the new days, counted dates and pay share are stored (audited per request): the approver decides on
//!   the count of today, and the approval deducts it. One that would count no day at all is left as it was and told.
//! - APPROVED: only told. A change of an approved leave goes through HR (T-0153); payroll and balances keep what was
//!   approved.
//!
//! Calendar-day types never change with a holiday. The facts of the approvals request (`days`) keep the count of
//! submit (the approvals module owns them).

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde_json::json;
use uuid::Uuid;

use crate::counting::DayCounter;
use crate::holidays::HolidayTouchedLeave;
use crate::law::{DayCount, PayTier};
use crate::privacy::PrivateLeave;
use crate::query_failed;
use crate::requests::LeaveStatus;

pub const REQUEST_RECOUNTED: Action = Action::new("leave.request.recount");

/// What a holiday change did to the leave requests on its days.
#[derive(Debug, Default)]
pub(crate) struct Effects {
    pub recounted: Vec<HolidayTouchedLeave>,
    pub approved: Vec<HolidayTouchedLeave>,
    pub without_days: Vec<HolidayTouchedLeave>,
}

type Row = (
    Uuid,
    Uuid,
    String,
    String,
    NaiveDate,
    NaiveDate,
    i32,
    Option<Vec<NaiveDate>>,
    serde_json::Value,
);

/// After the holiday `holiday_id` changed on the days `spans` (joined, by first day), in the same transaction.
pub(crate) async fn after_holiday_change(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    holiday_id: Uuid,
    spans: &[(NaiveDate, NaiveDate)],
) -> Result<Effects, AppError> {
    let mut effects = Effects::default();
    if spans.is_empty() {
        return Ok(effects);
    }
    let (froms, tos): (Vec<NaiveDate>, Vec<NaiveDate>) = spans.iter().copied().unzip();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT r.id, r.employee_id, r.leave_type_code, r.status, r.start_date, r.end_date, r.days, r.counted_dates, \
           r.pay_breakdown \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND r.status IN ('PENDING', 'APPROVED') AND t.day_count = $4 \
           AND EXISTS (SELECT 1 FROM unnest($2::date[], $3::date[]) AS s (span_from, span_to) \
                       WHERE r.start_date <= s.span_to AND r.end_date >= s.span_from) \
         ORDER BY r.employee_id, r.start_date, r.id \
         FOR UPDATE OF r",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&froms)
    .bind(&tos)
    .bind(DayCount::Working.db_value())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read leave on changed holidays"))?;
    if rows.is_empty() {
        return Ok(effects);
    }
    let mut ids: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
    ids.dedup();
    let employees: HashMap<Uuid, _> = people::directory::employee_facts_of(tx, &ids)
        .await?
        .into_iter()
        .map(|facts| (facts.id, facts))
        .collect();
    let mut view = PrivateLeave::load(tx).await?;
    let mut counter: Option<(Uuid, DayCounter)> = None;
    for (id, employee_id, code, status, start, end, days, stored, pay_breakdown) in rows {
        let Some(employee) = employees.get(&employee_id) else {
            continue;
        };
        if counter.as_ref().is_none_or(|(of, _)| *of != employee_id) {
            counter = Some((employee_id, DayCounter::new(tx, Some(employee)).await?));
        }
        let Some((_, count)) = &counter else {
            continue;
        };
        let counted = count.count(tx, DayCount::Working, start, end).await?;
        let unchanged = match &stored {
            Some(dates) => *dates == counted.dates,
            None => i64::from(days) == counted.days,
        };
        if unchanged {
            continue;
        }
        let status = LeaveStatus::from_db(&status).ok_or_else(AppError::internal)?;
        let days_after = i32::try_from(counted.days).map_err(|_| AppError::internal())?;
        let touched = HolidayTouchedLeave {
            request_id: id,
            employee_id,
            leave_type_code: view.shown(tx, caller, employee_id, &code).await?.to_owned(),
            status,
            start_date: CivilDate::from_naive(start),
            end_date: CivilDate::from_naive(end),
            days_before: days,
            days_after,
        };
        match status {
            LeaveStatus::Pending if days_after == 0 => effects.without_days.push(touched),
            LeaveStatus::Pending => {
                store(tx, id, days_after, &counted.dates, pay_breakdown).await?;
                record(
                    tx,
                    caller,
                    meta,
                    holiday_id,
                    &touched,
                    stored.as_deref(),
                    &counted.dates,
                )
                .await?;
                effects.recounted.push(touched);
            }
            _ => effects.approved.push(touched),
        }
    }
    Ok(effects)
}

/// The new count of a PENDING request. A pay breakdown of one rate follows the days; one with sick tiers is
/// counted again at every reading anyway (T-0228).
async fn store(
    tx: &mut TenantTx,
    id: Uuid,
    days: i32,
    dates: &[NaiveDate],
    pay_breakdown: serde_json::Value,
) -> Result<(), AppError> {
    let mut tiers: Vec<PayTier> =
        serde_json::from_value(pay_breakdown).map_err(|_| AppError::internal())?;
    if let [only] = tiers.as_mut_slice() {
        only.days = days;
    }
    sqlx::query(
        "UPDATE leave_requests SET days = $3, counted_dates = $4, pay_breakdown = $5 \
         WHERE tenant_id = $1 AND id = $2 AND status = 'PENDING'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(days)
    .bind(dates)
    .bind(serde_json::to_value(&tiers).map_err(|_| AppError::internal())?)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("store recounted leave"))?;
    Ok(())
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    holiday_id: Uuid,
    touched: &HolidayTouchedLeave,
    before: Option<&[NaiveDate]>,
    after: &[NaiveDate],
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: REQUEST_RECOUNTED,
            entity_type: "leave_request",
            entity_id: Some(touched.request_id),
            before: Some(json!({ "days": touched.days_before, "counted_dates": before })),
            after: Some(json!({
                "days": touched.days_after, "counted_dates": after, "holiday_id": holiday_id,
            })),
        },
    )
    .await?;
    Ok(())
}
