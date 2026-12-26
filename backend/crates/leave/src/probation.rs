//! The leave module as the probation end sees it (card T-0211 S1): `leave` depends on `people`
//! (architecture/module-boundaries.md), so people defines the port [`ProbationCalendar`] and this
//! crate implements it. A day moves the end of probation when it is one of the company's Eid al-Fitr,
//! Eid al-Adha, National Day or Founding Day holidays, or a day of APPROVED sick leave (R-PR-09;
//! any other holiday counts). Read in the caller's tenant transaction; the binaries wire it in.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use db::TenantTx;
use people::probation::{PauseDays, PauseFuture, ProbationCalendar, ProbationPause};
use uuid::Uuid;

use crate::{ensure_setup, query_failed};

/// The leave type code of sick leave (Art. 117).
pub const SICK_CODE: &str = "sick";

/// [`ProbationCalendar`] backed by `leave_holidays` and `leave_requests`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LeaveProbationDays;

impl ProbationCalendar for LeaveProbationDays {
    fn pause_days<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> PauseFuture<'a> {
        Box::pin(async move {
            // The Saudi holidays are seeded on first use of leave.
            ensure_setup(tx).await?;
            // A holiday is a range (0093) and counts only once CONFIRMED (a PROPOSED one is shown,
            // never applied).
            let holidays: Vec<(NaiveDate, NaiveDate, String)> = sqlx::query_as(
                "SELECT holiday_date, end_date, code FROM leave_holidays \
                 WHERE tenant_id = $1 AND status = 'CONFIRMED' \
                   AND holiday_date <= $3 AND end_date >= $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(from)
            .bind(to)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read probation holidays"))?;
            let holidays: BTreeMap<NaiveDate, ProbationPause> = holidays
                .into_iter()
                .filter_map(|(start, end, code)| {
                    ProbationPause::of_holiday_code(&code).map(|pause| (start, end, pause))
                })
                .flat_map(|(start, end, pause)| {
                    start
                        .iter_days()
                        .take_while(move |day| *day <= end)
                        .filter(move |day| (from..=to).contains(day))
                        .map(move |day| (day, pause))
                })
                .collect();
            let sick: Vec<(Uuid, NaiveDate, NaiveDate)> = sqlx::query_as(
                "SELECT employee_id, start_date, end_date FROM leave_requests \
                 WHERE tenant_id = $1 AND employee_id = ANY($2) AND status = 'APPROVED' \
                   AND leave_type_code = $5 AND start_date <= $4 AND end_date >= $3 \
                 ORDER BY employee_id, start_date",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .bind(from)
            .bind(to)
            .bind(SICK_CODE)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read probation sick leave"))?;
            let mut days = PauseDays {
                holidays,
                ..PauseDays::default()
            };
            for (employee, start, end) in sick {
                days.sick.entry(employee).or_default().push((start, end));
            }
            Ok(days)
        })
    }
}
