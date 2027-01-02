//! The leave module as attendance sees it (card T-0120): `leave` depends on `time`
//! (architecture/module-boundaries.md), so attendance defines the port
//! [`attendance::AbsenceCalendar`] and this crate implements it — public holidays (CONFIRMED; the company's, and per
//! employee those of his own places, T-0254 S4) and APPROVED leave, read in the caller's tenant transaction. The binaries wire it in. The monthly attendance
//! sheet also sees the requests that wait for approval (T-0149). The spans keep the real type (payroll reads them);
//! what a reader may see of it is [`AbsenceCalendar::leave_mask`] ([`crate::privacy`], T-0247).

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use attendance::half_leave::LeaveHalf;
use attendance::{
    AbsenceCalendar, CalendarFuture, HolidayDates, LeaveMask, LeaveSpan, PendingLeave,
};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use uuid::Uuid;

use crate::half_day::DayPart;
use crate::holidays::HolidayRanges;
use crate::privacy::PrivateLeave;
use crate::{ensure_setup, query_failed};

/// The stored half of a request as attendance reads it. A row with a part and without its window (none is written
/// so; migration 0112 checks them together) is read as whole days: attendance then judges nothing of the day.
fn half_of(
    part: Option<&str>,
    start_minute: Option<i32>,
    end_minute: Option<i32>,
) -> Option<LeaveHalf> {
    Some(LeaveHalf {
        part: DayPart::from_db(part?)?.for_attendance(),
        start_minute: start_minute?,
        end_minute: end_minute?,
    })
}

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
        Box::pin(leave_spans(tx, employees, (from, to), None))
    }

    fn leave_in_force<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        days: (NaiveDate, NaiveDate),
        at: DateTime<Utc>,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(leave_spans(tx, employees, days, Some(at)))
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

/// The leave of `employees` that overlaps `from..=to`: approved today, or in force at `at`.
pub(crate) async fn leave_spans(
    tx: &mut TenantTx,
    employees: &[Uuid],
    (from, to): (NaiveDate, NaiveDate),
    at: Option<DateTime<Utc>>,
) -> Result<Vec<LeaveSpan>, kernel::AppError> {
    // The half of a half-day leave with its stored window (T-0253 S2); the id makes the order of two
    // halves of one date the same in every read.
    type Row = (
        Uuid,
        NaiveDate,
        NaiveDate,
        String,
        Option<String>,
        Option<i32>,
        Option<i32>,
    );
    let rows: Vec<Row> = sqlx::query_as(
                "SELECT employee_id, start_date, end_date, leave_type_code, day_part, part_start_minute, \
                 part_end_minute FROM leave_requests \
                 WHERE tenant_id = $1 AND employee_id = ANY($2) \
                   AND CASE WHEN $5::timestamptz IS NULL THEN status = 'APPROVED' \
                            ELSE (status = 'APPROVED' OR cancelled_at IS NOT NULL) AND decided_at <= $5 \
                                 AND (cancelled_at IS NULL OR cancelled_at > $5) END \
                   AND start_date <= $4 AND end_date >= $3 \
                 ORDER BY employee_id, start_date, part_start_minute NULLS FIRST, id",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .bind(from)
            .bind(to)
            .bind(at)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read approved leave"))?;
    Ok(rows
        .into_iter()
        .map(
            |(employee_id, start, end, leave_type_code, part, from, to)| LeaveSpan {
                employee_id,
                start,
                end,
                leave_type_code,
                half: half_of(part.as_deref(), from, to),
            },
        )
        .collect())
}
