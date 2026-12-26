//! The leave module as attendance sees it (card T-0120): `leave` depends on `time`
//! (architecture/module-boundaries.md), so attendance defines the port
//! [`attendance::AbsenceCalendar`] and this crate implements it — public holidays (CONFIRMED; the company's, and per
//! employee those of his own places, T-0254 S4) and APPROVED leave, read in the caller's tenant transaction. The binaries wire it in. The monthly attendance
//! sheet also sees the requests that wait for approval (T-0149). The spans keep the real type (payroll reads them);
//! what a reader may see of it is [`AbsenceCalendar::leave_mask`] ([`crate::privacy`], T-0247).

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use attendance::{
    AbsenceCalendar, CalendarFuture, HolidayDates, LeaveMask, LeaveSpan, PendingLeave,
};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use uuid::Uuid;

use crate::holidays::HolidayRanges;
use crate::privacy::PrivateLeave;
use crate::{ensure_setup, query_failed};

/// [`AbsenceCalendar`] backed by `leave_holidays` and `leave_requests`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LeaveCalendar;

impl AbsenceCalendar for LeaveCalendar {
    fn holidays<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async move {
            // The Saudi holidays are seeded on first use of leave.
            ensure_setup(tx).await?;
            crate::holidays::company_dates(tx, from, to).await
        })
    }

    fn holidays_of<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, HolidayDates> {
        Box::pin(async move {
            ensure_setup(tx).await?;
            let ranges = HolidayRanges::read(tx, from, to).await?;
            let everyone = ranges.dates(None, from, to);
            let mut own = HashMap::new();
            // Most companies have holidays of the whole company only: no person is read then.
            if !ranges.only_company() {
                let places = crate::holidays::places_of(tx, employees).await?;
                for (employee, place) in &places {
                    let mine: BTreeSet<NaiveDate> = ranges
                        .dates(Some(place), from, to)
                        .difference(&everyone)
                        .copied()
                        .collect();
                    if !mine.is_empty() {
                        own.insert(*employee, mine);
                    }
                }
            }
            Ok(HolidayDates { everyone, own })
        })
    }

    fn approved_leave<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async move {
            let rows: Vec<(Uuid, NaiveDate, NaiveDate, String)> = sqlx::query_as(
                "SELECT employee_id, start_date, end_date, leave_type_code FROM leave_requests \
                 WHERE tenant_id = $1 AND employee_id = ANY($2) AND status = 'APPROVED' \
                   AND start_date <= $4 AND end_date >= $3 ORDER BY employee_id, start_date",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .bind(from)
            .bind(to)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read approved leave"))?;
            Ok(rows
                .into_iter()
                .map(|(employee_id, start, end, leave_type_code)| LeaveSpan {
                    employee_id,
                    start,
                    end,
                    leave_type_code,
                })
                .collect())
        })
    }

    fn pending_leave<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<PendingLeave>> {
        type Row = (Uuid, Option<Uuid>, Uuid, NaiveDate, NaiveDate, String);
        Box::pin(async move {
            let rows: Vec<Row> = sqlx::query_as(
                "SELECT id, approval_request_id, employee_id, start_date, end_date, leave_type_code \
                 FROM leave_requests WHERE tenant_id = $1 AND employee_id = ANY($2) AND status = 'PENDING' \
                   AND start_date <= $4 AND end_date >= $3 ORDER BY employee_id, start_date, id",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .bind(from)
            .bind(to)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read leave waiting for approval"))?;
            Ok(rows
                .into_iter()
                .map(
                    |(id, approval_request_id, employee_id, start, end, leave_type_code)| {
                        PendingLeave {
                            id,
                            approval_request_id,
                            employee_id,
                            start,
                            end,
                            leave_type_code,
                        }
                    },
                )
                .collect())
        })
    }

    fn lost_share<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        date: NaiveDate,
        code: &'a str,
        at: Option<DateTime<Utc>>,
    ) -> CalendarFuture<'a, i32> {
        Box::pin(crate::payroll::lost_share_on(tx, employee, date, code, at))
    }

    fn leave_mask<'a, 'c: 'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'c>,
        leaves: &'a [(Uuid, String)],
    ) -> CalendarFuture<'a, LeaveMask> {
        Box::pin(async move { PrivateLeave::load(tx).await?.mask(tx, caller, leaves).await })
    }
}
