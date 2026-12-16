//! The daily job of the monthly sheets (T-0149 part 2b, spec ux/15 §7, §8, §11): after a month has
//! ended
//! 1. the days after an early closing day, and the week that ends in them, become differences once
//!    per confirmed version ([`super::reconcile::judge_later_days`]);
//! 2. in the first days of the new month, everybody whose own days still need something is told
//!    once (`ATTENDANCE_OPEN_DAYS`: no minutes, no reason).
//!
//! Both steps may run again: the version is marked, and a notice has one key per sheet. Every legal
//! entity has its own transaction, so the others go on working meanwhile.

use std::sync::Arc;

use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, Clock};
use people::directory::EmployeeFacts;
use serde_json::json;
use uuid::Uuid;

use super::days::{Decidable, SheetDay};
use super::{Records, ensure_sheet, last_day, month_text, reconcile, records_with, scope_of};
use crate::AbsenceCalendar;

pub const MONTH_END_JOB: JobKind = JobKind::from_static("time.sheet.month_end");
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("time.sheet_month_end");
/// 01:20 in Saudi Arabia, every day.
pub const CRON: &str = "20 1 * * *";
/// Open days of the last month are announced until this day of the month.
const ANNOUNCE_UNTIL: u32 = 10;

/// What one run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ran {
    /// Differences from days after a closing day.
    pub differences: u64,
    pub notices: u64,
}

/// Registers the company's schedule if it does not exist yet (in the caller's transaction).
pub(super) async fn ensure_schedule(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<(), AppError> {
    if jobs::schedule_exists(tx, &SCHEDULE).await? {
        return Ok(());
    }
    let spec = ScheduleSpec {
        name: SCHEDULE,
        kind: MONTH_END_JOB,
        payload: json!({}),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

/// The [`MONTH_END_JOB`] handler.
#[derive(Clone)]
pub struct MonthEndHandler {
    pub calendar: Arc<dyn AbsenceCalendar>,
    pub clock: Arc<dyn Clock>,
}

impl JobHandler for MonthEndHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let now = self.clock.now();
            let mut tx = job.begin().await?;
            let entities = entities(&mut tx).await.map_err(|error| failed(&error))?;
            tx.commit().await?;
            let mut ran = Ran::default();
            let mut failure = None;
            for entity in entities {
                // Its own transaction (d415-7): only this legal entity waits while it is judged, and
                // what is done stays done when another one fails.
                let mut tx = job.begin().await?;
                match run(self.calendar.as_ref(), &mut tx, entity, now).await {
                    Ok(one) => {
                        tx.commit().await?;
                        ran.differences += one.differences;
                        ran.notices += one.notices;
                    }
                    Err(error) => failure = Some(failed(&error)),
                }
            }
            if let Some(failure) = failure {
                return Err(failure);
            }
            tracing::info!(
                differences = ran.differences,
                notices = ran.notices,
                "attendance month-end job done"
            );
            Ok(())
        })
    }
}

fn failed(error: &AppError) -> JobFailure {
    tracing::error!(code = ?error.code, "attendance month-end job failed");
    JobFailure::retry("attendance month-end job failed")
}

/// The legal entities of the transaction's company.
pub async fn entities(tx: &mut TenantTx) -> Result<Vec<Uuid>, AppError> {
    let names = tenancy::legal_entities::names(tx).await?;
    Ok(names.into_iter().map(|(id, _, _)| id).collect())
}

/// One run for one legal entity at `now`. Run again, it does nothing twice.
pub async fn run(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    entity: Uuid,
    now: DateTime<Utc>,
) -> Result<Ran, AppError> {
    let today = approvals::saudi_date(now);
    let mut ran = Ran {
        differences: judge_later_days(calendar, tx, entity, None, today).await?,
        ..Ran::default()
    };
    if today.day() > ANNOUNCE_UNTIL {
        return Ok(ran);
    }
    let Some(month) = today
        .with_day(1)
        .and_then(|first| first.checked_sub_months(Months::new(1)))
    else {
        return Ok(ran);
    };
    ran.notices = announce(calendar, tx, entity, month, today).await?;
    Ok(ran)
}

/// Judges the later days of every confirmed sheet of `entity` that waits for it.
pub(super) async fn judge_later_days(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    entity: Uuid,
    before: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<u64, AppError> {
    let mut differences = 0;
    for sheet in reconcile::sheets_with_later_days(tx, entity, before, today).await? {
        reconcile::lock_entity(tx, entity, true).await?;
        differences += reconcile::judge_later_days(calendar, tx, sheet).await?;
    }
    Ok(differences)
}

/// Tells everybody whose own days of `month` still need something, while the sheet is open. Nobody
/// when the month has no punch at all: the company does not punch, or the device file is missing.
async fn announce(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    entity: Uuid,
    month: NaiveDate,
    today: NaiveDate,
) -> Result<u64, AppError> {
    let scope = scope_of(tx, entity, (month, last_day(month)), today).await?;
    if scope.version().is_some() {
        return Ok(0);
    }
    let mut people: Vec<EmployeeFacts> =
        people::directory::employees_employed_between(tx, scope.from, scope.to).await?;
    people.retain(|person| person.legal_entity_id == entity);
    let records = records_with(calendar, tx, &scope, &people).await?;
    if !records.days.values().flatten().any(SheetDay::has_punch) {
        return Ok(0);
    }
    let members: Vec<Uuid> = people
        .iter()
        .filter(|person| needs_something(person.id, &records))
        .filter_map(|person| person.membership_id)
        .collect();
    if members.is_empty() {
        return Ok(0);
    }
    let sheet = ensure_sheet(tx, entity, month).await?;
    let notice = alerts::Notice::new(
        alerts::NotificationKind::AttendanceOpenDays,
        alerts::EntityType::AttendanceSheet,
        sheet,
    )
    .with(alerts::NotificationParams {
        period: Some(month_text(month)),
        ..Default::default()
    });
    alerts::notify(tx, &notice, &members).await
}

/// He can still do something himself: an absence or a missing punch that nobody decided, without a
/// request of his that already waits.
fn needs_something(employee: Uuid, records: &Records) -> bool {
    if records.exclusions.contains_key(&employee) {
        return false;
    }
    records
        .days
        .get(&employee)
        .into_iter()
        .flatten()
        .any(|day| {
            let open = [Decidable::Absence, Decidable::MissingPunch]
                .into_iter()
                .any(|item| day.has(item) && records.decision(employee, day, item).is_none());
            open && !records.corrections.contains_key(&(employee, day.date))
                && super::read::pending_leave_on(records, employee, day.date).is_none()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schedule_parses() {
        assert!(CronSchedule::saudi(CRON).is_ok());
        assert!(jobs::is_valid_name(SCHEDULE.as_str()));
        assert!(jobs::is_valid_name(MONTH_END_JOB.as_str()));
    }
}
