//! The tasks report (spec 11 §9.3): created, done on time / late, open overdue, closed without
//! proof (with reason, who, when) and the average time to close per source, for a period of the
//! company's calendar. Needs `tasks.task.read` with scope ALL. Never comments or details.

use access::Caller;
use chrono::{Datelike, NaiveDate};
use kernel::{AppError, CivilDate, Timestamp};
use sqlx::Row;
use uuid::Uuid;

use crate::model::{TaskReport, TaskSource, TaskSourceAverage, TaskUnprovenRow};
use crate::store::Refs;
use crate::tasks::company_day;
use crate::{TASK_READ, Tasks, invalid, query_failed};

const MAX_DAYS: i64 = 366;
const MAX_UNPROVEN: i64 = 500;

/// (task, number, title, reason, closed by, closed at) of a task closed without proof.
type UnprovenRow = (
    Uuid,
    String,
    String,
    Option<String>,
    Option<Uuid>,
    chrono::DateTime<chrono::Utc>,
);

/// Figures of `from..=to` (default: this month of the company's calendar).
pub async fn report(
    module: &Tasks,
    caller: &Caller<'_>,
    from: Option<CivilDate>,
    to: Option<CivilDate>,
) -> Result<TaskReport, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TASK_READ).await?;
    let day = company_day(&mut tx, module.clock.now()).await?;
    let first =
        NaiveDate::from_ymd_opt(day.today.year(), day.today.month(), 1).unwrap_or(day.today);
    let from = from.map_or(first, |d| d.as_naive());
    let to = to.map_or(day.today, |d| d.as_naive());
    if to < from {
        return Err(invalid("to", "BEFORE_FROM"));
    }
    if (to - from).num_days() > MAX_DAYS {
        return Err(invalid("to", "PERIOD_TOO_LONG"));
    }
    let zone = day.zone.name();
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // What the reader must not know of is in no figure either: the difference to the list would tell him.
    let kept = crate::reach::kept_from(&mut tx, caller).await?;
    let row = sqlx::query(
        "SELECT \
           count(*) FILTER (WHERE (created_at AT TIME ZONE $4)::date BETWEEN $2 AND $3) AS created, \
           count(*) FILTER (WHERE state = 'DONE' AND (closed_at AT TIME ZONE $4)::date BETWEEN $2 AND $3 \
                            AND (due_on IS NULL OR (closed_at AT TIME ZONE $4)::date <= due_on)) AS on_time, \
           count(*) FILTER (WHERE state = 'DONE' AND (closed_at AT TIME ZONE $4)::date BETWEEN $2 AND $3 \
                            AND (closed_at AT TIME ZONE $4)::date > due_on) AS late, \
           count(*) FILTER (WHERE state IN ('OPEN', 'IN_PROGRESS', 'WAITING') AND due_on < $5) AS open_overdue, \
           count(*) FILTER (WHERE closed_as = 'UNPROVEN' AND (closed_at AT TIME ZONE $4)::date BETWEEN $2 AND $3) \
             AS unproven \
         FROM tasks WHERE tenant_id = $1 \
           AND (record_id IS NULL OR record_id <> ALL($6)) AND (source_ref IS NULL OR source_ref <> ALL($6))",
    )
    .bind(tenant)
    .bind(from)
    .bind(to)
    .bind(zone)
    .bind(day.today)
    .bind(&kept)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("task report figures"))?;
    let count = |column: &str| -> Result<i64, AppError> {
        row.try_get(column).map_err(query_failed("read report"))
    };
    let averages: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT source, count(*), coalesce(round(avg(extract(epoch FROM closed_at - created_at)) / 3600), 0)::bigint \
         FROM tasks WHERE tenant_id = $1 AND state = 'DONE' AND (closed_at AT TIME ZONE $4)::date BETWEEN $2 AND $3 \
           AND (record_id IS NULL OR record_id <> ALL($5)) AND (source_ref IS NULL OR source_ref <> ALL($5)) \
         GROUP BY source ORDER BY source",
    )
    .bind(tenant)
    .bind(from)
    .bind(to)
    .bind(zone)
    .bind(&kept)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("task report averages"))?;
    let unproven: Vec<UnprovenRow> =
        sqlx::query_as(
            "SELECT id, number, title, close_reason, closed_by_membership_id, closed_at FROM tasks \
             WHERE tenant_id = $1 AND closed_as = 'UNPROVEN' AND (closed_at AT TIME ZONE $4)::date BETWEEN $2 AND $3 \
               AND (record_id IS NULL OR record_id <> ALL($6)) AND (source_ref IS NULL OR source_ref <> ALL($6)) \
             ORDER BY closed_at DESC, id LIMIT $5",
        )
        .bind(tenant)
        .bind(from)
        .bind(to)
        .bind(zone)
        .bind(MAX_UNPROVEN)
        .bind(&kept)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("task report unproven"))?;
    let people: Vec<Uuid> = unproven.iter().filter_map(|row| row.4).collect();
    let refs = Refs::load(&mut tx, &people, &[], &[]).await?;
    let report = TaskReport {
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
        created: count("created")?,
        done_on_time: count("on_time")?,
        done_late: count("late")?,
        open_overdue: count("open_overdue")?,
        closed_unproven: count("unproven")?,
        by_source: averages
            .into_iter()
            .filter_map(|(source, closed, hours)| {
                TaskSource::from_db(&source).map(|source| TaskSourceAverage {
                    source,
                    closed,
                    average_hours: hours,
                })
            })
            .collect(),
        unproven: unproven
            .into_iter()
            .map(|(task_id, number, title, reason, by, at)| TaskUnprovenRow {
                task_id,
                number,
                title,
                reason,
                closed_by: refs.member(by),
                closed_at: Timestamp::from_datetime(at),
            })
            .collect(),
    };
    tx.commit().await?;
    Ok(report)
}
