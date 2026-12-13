//! The per-company job (spec 11 §5, §11.3 engine (3)): every hour at :15, in the company's
//! timezone (`general.timezone`, D8 calendar days):
//! 1. repeating tasks — the occurrences now within their lead time are created (D7);
//! 2. TASK_DUE_SOON `tasks.remind_before_days` before the due date (0 = off);
//! 3. TASK_DUE_TODAY on the due day from 09:00 company time;
//! 4. TASK_OVERDUE on overdue day 1, then every `tasks.overdue_repeat_days`;
//! 5. TASK_ESCALATED once per due date when overdue ≥ the task's escalation days (else
//!    `tasks.escalate_after_days`, 0 = off) — to the creator (manual) or the escalation role.
//!
//! Hourly + notification dedupe keys (task, kind, due date, day) make every step idempotent: a
//! re-run, a retry or two workers add nothing. A fixed clock drives it in tests.

use std::sync::Arc;

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, Clock};
use serde_json::json;

use crate::model::{OPEN_STATES, TaskEventKind};
use crate::query_failed;
use crate::store::{self, TaskRow};
use crate::time::{company_zone, local_hour, local_today};

pub const DAILY_JOB: JobKind = JobKind::from_static("tasks.daily.run");
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("tasks.daily");
/// Every hour at :15 (the company's own 00:15 included, whatever its zone).
pub const CRON: &str = "15 * * * *";
/// TASK_DUE_TODAY is sent from this hour of the company's day.
pub const DUE_TODAY_HOUR: u32 = 9;
const MAX_TASKS: i64 = 5000;

/// What one run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ran {
    pub occurrences: u64,
    pub due_soon: u64,
    pub due_today: u64,
    pub overdue: u64,
    pub escalated: u64,
}

/// Registers the company's schedule if it does not exist yet (in the caller's transaction).
pub async fn ensure_schedule(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<(), AppError> {
    if jobs::schedule_exists(tx, &SCHEDULE).await? {
        return Ok(());
    }
    let spec = ScheduleSpec {
        name: SCHEDULE,
        kind: DAILY_JOB,
        payload: json!({}),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

/// The [`DAILY_JOB`] handler.
#[derive(Clone)]
pub struct DailyHandler {
    pub clock: Arc<dyn Clock>,
}

impl DailyHandler {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        DailyHandler { clock }
    }
}

impl JobHandler for DailyHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let mut tx = job.begin().await?;
            let ran = run(&mut tx, self.clock.now()).await.map_err(|error| {
                tracing::error!(code = ?error.code, "tasks daily job failed");
                JobFailure::retry("tasks daily job failed")
            })?;
            tx.commit().await?;
            tracing::info!(
                occurrences = ran.occurrences,
                overdue = ran.overdue,
                escalated = ran.escalated,
                "tasks daily job done"
            );
            Ok(())
        })
    }
}

/// Whether an overdue notice is due on overdue day `days` (1, then every `repeat` days).
pub fn overdue_notice_day(days: i64, repeat: i64) -> bool {
    days >= 1 && (days - 1) % repeat.max(1) == 0
}

/// One run for the transaction's company at `now`.
pub async fn run(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<Ran, AppError> {
    let settings = tenancy::settings::current_settings(tx).await?;
    let zone = company_zone(&settings.timezone);
    let today = local_today(now, &zone);
    let hour = local_hour(now, &zone);
    let mut ran = Ran {
        occurrences: crate::series::create_due(tx, today).await?,
        ..Ran::default()
    };
    let remind_before = i64::from(settings.tasks_remind_before_days);
    let repeat = i64::from(settings.tasks_overdue_repeat_days);
    let escalate_default = i64::from(settings.tasks_escalate_after_days);
    let rows = sqlx::query(concat!(
        "SELECT ",
        crate::store::task_columns!(),
        " FROM tasks t WHERE t.tenant_id = $1 AND t.state = ANY($2) AND t.due_on IS NOT NULL \
           AND t.due_on <= $3 ORDER BY t.due_on, t.id LIMIT $4"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(OPEN_STATES.as_slice())
    .bind(crate::time::add_days(today, remind_before.max(0)))
    .bind(MAX_TASKS)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("due tasks"))?;
    let rows = rows
        .iter()
        .map(store::to_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task"))?;
    let hr_admin = access::roles::find_role(tx, "hr_admin")
        .await?
        .map(|role| role.id);
    for row in rows {
        let Some(due) = row.due_on else {
            continue;
        };
        let left = (due - today).num_days();
        let doers = store::doers(tx, &row).await?;
        let key = |suffix: &str| format!("{due}.{suffix}");
        if remind_before > 0 && left == remind_before {
            ran.due_soon += store::notify(
                tx,
                alerts::NotificationKind::TaskDueSoon,
                &row,
                &doers,
                None,
                Some(key("soon")),
            )
            .await?;
        }
        if left == 0 && hour >= DUE_TODAY_HOUR {
            ran.due_today += store::notify(
                tx,
                alerts::NotificationKind::TaskDueToday,
                &row,
                &doers,
                None,
                Some(key("today")),
            )
            .await?;
        }
        let overdue = -left;
        if overdue_notice_day(overdue, repeat) {
            ran.overdue += store::notify(
                tx,
                alerts::NotificationKind::TaskOverdue,
                &row,
                &doers,
                None,
                Some(key(&format!("d{overdue}"))),
            )
            .await?;
        }
        let escalate_after = row.escalation_days.map_or(escalate_default, i64::from);
        if escalate_after > 0 && overdue >= escalate_after {
            ran.escalated += escalate(tx, &row, due, hr_admin).await?;
        }
    }
    Ok(ran)
}

/// Tells the creator (manual task) or the escalation role (automatic task; default HR admin) once
/// per due date; the first notice adds an ESCALATED timeline event.
async fn escalate(
    tx: &mut TenantTx,
    row: &TaskRow,
    due: NaiveDate,
    hr_admin: Option<uuid::Uuid>,
) -> Result<u64, AppError> {
    let recipients = match (
        row.creator_membership_id,
        row.escalation_role_id.or(hr_admin),
    ) {
        (Some(creator), _) => vec![creator],
        (None, Some(role)) => access::pools::members(tx, role).await?,
        (None, None) => Vec::new(),
    };
    let sent = store::notify(
        tx,
        alerts::NotificationKind::TaskEscalated,
        row,
        &recipients,
        row.assignee_membership_id,
        Some(format!("{due}.esc")),
    )
    .await?;
    if sent > 0 {
        store::event(
            tx,
            row.id,
            TaskEventKind::Escalated,
            None,
            row.rule_id,
            None,
            Some(due.to_string()),
            None,
        )
        .await?;
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overdue_notices_on_day_one_then_every_n_days() {
        // Spec 11 §13 check 6: due yesterday → day 1; repeat 3 → again on day 4, 7 …
        let days: Vec<i64> = (0..=8).filter(|d| overdue_notice_day(*d, 3)).collect();
        assert_eq!(days, vec![1, 4, 7]);
        assert!(overdue_notice_day(2, 1));
        assert!(!overdue_notice_day(0, 1));
    }

    #[test]
    fn the_schedule_parses() {
        assert!(CronSchedule::saudi(CRON).is_ok());
        assert!(jobs::is_valid_name(SCHEDULE.as_str()));
        assert!(jobs::is_valid_name(DAILY_JOB.as_str()));
    }
}
