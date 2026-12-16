//! Repeating manual tasks (spec 11 §4 «التكرار», D7): a series keeps the repeat rule and the next
//! due date; the daily job creates the next occurrence `lead_days` before its due date (setting
//! `tasks.repeat_lead_days`, frozen on the series). Earlier occurrences stay open and go overdue.
//! «إيقاف التكرار» stops future occurrences only.

use access::Caller;
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, FieldError, Timestamp};
use sqlx::Row;
use uuid::Uuid;

use crate::model::{
    TaskEventKind, TaskRepeatEnd, TaskRepeatFrequency, TaskRepeatInput, TaskSeries,
};
use crate::store::{self, NewTask};
use crate::time::{add_days, day_in_month, iso_weekday};
use crate::{Tasks, field_error, query_failed};

/// At most this many occurrences of one series are created by one run (catch-up after downtime).
const MAX_CATCH_UP: usize = 10;

/// A checked repeat rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesRule {
    pub frequency: TaskRepeatFrequency,
    pub interval_days: Option<i32>,
    pub weekdays: Vec<i32>,
    pub month_day: Option<i32>,
    pub ends: TaskRepeatEnd,
    pub ends_after: Option<i32>,
    pub ends_on: Option<NaiveDate>,
}

/// Checks `input` (problems under `repeat.*`) and returns the rule the database stores.
pub(crate) fn check(input: &TaskRepeatInput, problems: &mut Vec<FieldError>) -> SeriesRule {
    let ends = input.ends.unwrap_or(TaskRepeatEnd::Never);
    let mut rule = SeriesRule {
        frequency: input.frequency,
        interval_days: None,
        weekdays: Vec::new(),
        month_day: None,
        ends,
        ends_after: None,
        ends_on: None,
    };
    match input.frequency {
        TaskRepeatFrequency::EveryNDays => match input.interval_days {
            Some(days) if (1..=365).contains(&days) => rule.interval_days = Some(days),
            Some(_) => problems.push(field_error("repeat.interval_days", "OUT_OF_RANGE")),
            None => problems.push(field_error("repeat.interval_days", "REQUIRED")),
        },
        TaskRepeatFrequency::Weekly => {
            let mut days = input.weekdays.clone();
            days.sort_unstable();
            days.dedup();
            if days.is_empty() {
                problems.push(field_error("repeat.weekdays", "REQUIRED"));
            } else if days.iter().any(|day| !(1..=7).contains(day)) {
                problems.push(field_error("repeat.weekdays", "OUT_OF_RANGE"));
            }
            rule.weekdays = days;
        }
        TaskRepeatFrequency::Monthly => match input.month_day {
            Some(day) if (1..=31).contains(&day) => rule.month_day = Some(day),
            Some(_) => problems.push(field_error("repeat.month_day", "OUT_OF_RANGE")),
            None => problems.push(field_error("repeat.month_day", "REQUIRED")),
        },
        TaskRepeatFrequency::Daily | TaskRepeatFrequency::Yearly => {}
    }
    match ends {
        TaskRepeatEnd::AfterCount => match input.ends_after {
            Some(count) if (1..=500).contains(&count) => rule.ends_after = Some(count),
            Some(_) => problems.push(field_error("repeat.ends_after", "OUT_OF_RANGE")),
            None => problems.push(field_error("repeat.ends_after", "REQUIRED")),
        },
        TaskRepeatEnd::OnDate => match input.ends_on {
            Some(date) => rule.ends_on = Some(date.as_naive()),
            None => problems.push(field_error("repeat.ends_on", "REQUIRED")),
        },
        TaskRepeatEnd::Never => {}
    }
    rule
}

/// The due date after `due` under `rule`, ignoring the end.
pub(crate) fn following(rule: &SeriesRule, due: NaiveDate) -> Option<NaiveDate> {
    match rule.frequency {
        TaskRepeatFrequency::Daily => Some(add_days(due, 1)),
        TaskRepeatFrequency::EveryNDays => Some(add_days(due, i64::from(rule.interval_days?))),
        TaskRepeatFrequency::Weekly => (1..=7)
            .map(|step| add_days(due, step))
            .find(|date| rule.weekdays.is_empty() || rule.weekdays.contains(&iso_weekday(*date))),
        TaskRepeatFrequency::Monthly => {
            let (year, month) = if due.month() == 12 {
                (due.year() + 1, 1)
            } else {
                (due.year(), due.month() + 1)
            };
            day_in_month(year, month, u32::try_from(rule.month_day?).ok()?)
        }
        TaskRepeatFrequency::Yearly => day_in_month(due.year() + 1, due.month(), due.day()),
    }
}

/// The next due date after `due` when the series has created `occurrences` so far; `None` = ended.
pub(crate) fn next_due(rule: &SeriesRule, due: NaiveDate, occurrences: i32) -> Option<NaiveDate> {
    if rule.ends_after.is_some_and(|count| occurrences >= count) {
        return None;
    }
    let next = following(rule, due)?;
    if rule.ends_on.is_some_and(|end| next > end) {
        return None;
    }
    Some(next)
}

/// A new series whose first occurrence (created by the caller) is due on `first_due`.
pub(crate) async fn insert(
    tx: &mut TenantTx,
    creator: Uuid,
    rule: &SeriesRule,
    first_due: NaiveDate,
    lead_days: i32,
) -> Result<Uuid, AppError> {
    let next = next_due(rule, first_due, 1);
    sqlx::query_scalar(
        "INSERT INTO task_series (tenant_id, creator_membership_id, frequency, interval_days, weekdays, month_day, \
           ends, ends_after, ends_on, occurrences, next_due_on, lead_days) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 1, $10, $11) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(creator)
    .bind(rule.frequency.db_value())
    .bind(rule.interval_days)
    .bind(&rule.weekdays)
    .bind(rule.month_day)
    .bind(rule.ends.db_value())
    .bind(rule.ends_after)
    .bind(rule.ends_on)
    .bind(next)
    .bind(lead_days.clamp(0, 30))
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert task series"))
}

struct SeriesRow {
    id: Uuid,
    creator: Uuid,
    rule: SeriesRule,
    occurrences: i32,
    next_due_on: Option<NaiveDate>,
    lead_days: i32,
    stopped_at: Option<DateTime<Utc>>,
}

fn to_series(row: &sqlx::postgres::PgRow) -> Result<SeriesRow, sqlx::Error> {
    let code = |column: &str| -> Result<String, sqlx::Error> { row.try_get(column) };
    let bad = || sqlx::Error::Decode("unknown code".into());
    Ok(SeriesRow {
        id: row.try_get("id")?,
        creator: row.try_get("creator_membership_id")?,
        rule: SeriesRule {
            frequency: TaskRepeatFrequency::from_db(&code("frequency")?).ok_or_else(bad)?,
            interval_days: row.try_get("interval_days")?,
            weekdays: row.try_get("weekdays")?,
            month_day: row.try_get("month_day")?,
            ends: TaskRepeatEnd::from_db(&code("ends")?).ok_or_else(bad)?,
            ends_after: row.try_get("ends_after")?,
            ends_on: row.try_get("ends_on")?,
        },
        occurrences: row.try_get("occurrences")?,
        next_due_on: row.try_get("next_due_on")?,
        lead_days: row.try_get("lead_days")?,
        stopped_at: row.try_get("stopped_at")?,
    })
}

macro_rules! series_columns {
    () => {
        "id, creator_membership_id, frequency, interval_days, weekdays, month_day, ends, ends_after, ends_on, \
         occurrences, next_due_on, lead_days, stopped_at"
    };
}

fn view(row: &SeriesRow) -> TaskSeries {
    TaskSeries {
        id: row.id,
        frequency: row.rule.frequency,
        interval_days: row.rule.interval_days,
        weekdays: row.rule.weekdays.clone(),
        month_day: row.rule.month_day,
        ends: row.rule.ends,
        ends_after: row.rule.ends_after,
        ends_on: row.rule.ends_on.map(CivilDate::from_naive),
        occurrences: row.occurrences,
        next_due_on: row.next_due_on.map(CivilDate::from_naive),
        stopped_at: row.stopped_at.map(Timestamp::from_datetime),
    }
}

/// The series `id` as the task page shows it (no permission check: the caller reads its task).
pub(crate) async fn load_view(tx: &mut TenantTx, id: Uuid) -> Result<Option<TaskSeries>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        series_columns!(),
        " FROM task_series WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read task series"))?;
    Ok(row
        .as_ref()
        .map(to_series)
        .transpose()
        .map_err(query_failed("decode task series"))?
        .map(|series| view(&series)))
}

/// The creator stops future occurrences (existing ones stay). Idempotent. 404 for anyone else.
pub async fn stop(module: &Tasks, caller: &Caller<'_>, id: Uuid) -> Result<TaskSeries, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let row = sqlx::query(concat!(
        "SELECT ",
        series_columns!(),
        " FROM task_series WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("lock task series"))?;
    let mut series = row
        .as_ref()
        .map(to_series)
        .transpose()
        .map_err(query_failed("decode task series"))?
        .filter(|series| series.creator == caller.principal.membership_id)
        .ok_or_else(AppError::not_found)?;
    if series.stopped_at.is_none() {
        let now = module.clock.now();
        sqlx::query("UPDATE task_series SET stopped_at = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("stop task series"))?;
        series.stopped_at = Some(now);
        let latest: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM tasks WHERE tenant_id = $1 AND series_id = $2 ORDER BY due_on DESC, created_at DESC LIMIT 1",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("find latest occurrence"))?;
        if let Some(task) = latest {
            store::event(
                &mut tx,
                task,
                TaskEventKind::SeriesStopped,
                Some(caller.principal.membership_id),
                None,
                None,
                None,
                None,
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(view(&series))
}

/// Daily job: creates every occurrence due within its lead time (`next_due_on - lead_days <=
/// today`), copying the series' first task (title, details, people, priority, proof, checklist).
/// Idempotent: one occurrence per (series, due date). Returns the number created.
pub(crate) async fn create_due(tx: &mut TenantTx, today: NaiveDate) -> Result<u64, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        series_columns!(),
        " FROM task_series WHERE tenant_id = $1 AND stopped_at IS NULL AND next_due_on IS NOT NULL \
           AND next_due_on - lead_days <= $2 ORDER BY next_due_on, id LIMIT 500 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("due task series"))?;
    let series = rows
        .iter()
        .map(to_series)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode task series"))?;
    let mut created = 0;
    for mut one in series {
        let Some(prototype) = prototype(tx, one.id).await? else {
            continue;
        };
        for _ in 0..MAX_CATCH_UP {
            let Some(due) = one
                .next_due_on
                .filter(|due| add_days(*due, -i64::from(one.lead_days)) <= today)
            else {
                break;
            };
            let task = NewTask {
                due_on: Some(due),
                ..prototype.clone()
            };
            if let Some(id) = store::insert(tx, &task, due.year()).await? {
                created += 1;
                let row = store::load(tx, id).await?.ok_or_else(AppError::internal)?;
                let doers = store::doers(tx, &row).await?;
                store::notify(
                    tx,
                    alerts::NotificationKind::TaskAssigned,
                    &row,
                    &doers,
                    None,
                    None,
                )
                .await?;
            }
            one.occurrences += 1;
            one.next_due_on = next_due(&one.rule, due, one.occurrences);
        }
        sqlx::query(
            "UPDATE task_series SET occurrences = $3, next_due_on = $4 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(one.id)
        .bind(one.occurrences)
        .bind(one.next_due_on)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("advance task series"))?;
    }
    Ok(created)
}

/// The first task of a series as a template for the next occurrences.
async fn prototype(tx: &mut TenantTx, series_id: Uuid) -> Result<Option<NewTask>, AppError> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM tasks WHERE tenant_id = $1 AND series_id = $2 ORDER BY created_at, id LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(series_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find series prototype"))?;
    let Some(id) = id else {
        return Ok(None);
    };
    let Some(row) = store::load(tx, id).await? else {
        return Ok(None);
    };
    let checklist = crate::tasks::checklist_items(tx, id)
        .await?
        .into_iter()
        .map(|(_, _, text, _, _)| text)
        .collect();
    Ok(Some(NewTask {
        title: row.title,
        title_key: row.title_key,
        details: row.details,
        source: Some(row.source),
        record: row.record,
        subject_employee_id: row.subject_employee_id,
        requester_membership_id: row.requester_membership_id,
        creator_membership_id: row.creator_membership_id,
        template_id: row.template_id,
        series_id: Some(series_id),
        // A taken pool task goes back to the pool for the next occurrence.
        assignee_membership_id: if row.pool_role_id.is_some() {
            None
        } else {
            row.assignee_membership_id
        },
        pool_role_id: row.pool_role_id,
        priority: Some(row.priority),
        proof_mode: Some(row.proof_mode),
        proof_state: row.proof_state,
        reassign_allowed: Some(row.reassign_allowed),
        checklist,
        result_fields: row.result_fields,
        ..NewTask::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn rule(frequency: TaskRepeatFrequency) -> SeriesRule {
        SeriesRule {
            frequency,
            interval_days: None,
            weekdays: Vec::new(),
            month_day: None,
            ends: TaskRepeatEnd::Never,
            ends_after: None,
            ends_on: None,
        }
    }

    #[test]
    fn monthly_on_day_one_and_short_months() {
        let monthly = SeriesRule {
            month_day: Some(1),
            ..rule(TaskRepeatFrequency::Monthly)
        };
        assert_eq!(
            following(&monthly, date(2027, 1, 1)),
            Some(date(2027, 2, 1))
        );
        assert_eq!(
            following(&monthly, date(2026, 12, 1)),
            Some(date(2027, 1, 1))
        );
        let end_of_month = SeriesRule {
            month_day: Some(31),
            ..rule(TaskRepeatFrequency::Monthly)
        };
        assert_eq!(
            following(&end_of_month, date(2027, 1, 31)),
            Some(date(2027, 2, 28))
        );
        // Spec 11 §13 check 11: monthly on day 1 with lead 3 → the March occurrence is due 1 March and
        // is created on 26 Feb (1 March − 3 days).
        assert_eq!(add_days(date(2027, 3, 1), -3), date(2027, 2, 26));
    }

    #[test]
    fn weekly_daily_every_n_and_yearly() {
        let weekly = SeriesRule {
            weekdays: vec![1, 4],
            ..rule(TaskRepeatFrequency::Weekly)
        };
        // 2026-12-14 is a Monday → next is Thursday 17th, then Monday 21st.
        assert_eq!(
            following(&weekly, date(2026, 12, 14)),
            Some(date(2026, 12, 17))
        );
        assert_eq!(
            following(&weekly, date(2026, 12, 17)),
            Some(date(2026, 12, 21))
        );
        assert_eq!(
            following(&rule(TaskRepeatFrequency::Daily), date(2026, 12, 31)),
            Some(date(2027, 1, 1))
        );
        let every = SeriesRule {
            interval_days: Some(10),
            ..rule(TaskRepeatFrequency::EveryNDays)
        };
        assert_eq!(
            following(&every, date(2026, 12, 25)),
            Some(date(2027, 1, 4))
        );
        assert_eq!(
            following(&rule(TaskRepeatFrequency::Yearly), date(2028, 2, 29)),
            Some(date(2029, 2, 28))
        );
    }

    #[test]
    fn a_series_ends_after_a_count_or_a_date() {
        let count = SeriesRule {
            ends: TaskRepeatEnd::AfterCount,
            ends_after: Some(2),
            ..rule(TaskRepeatFrequency::Daily)
        };
        assert_eq!(
            next_due(&count, date(2027, 1, 1), 1),
            Some(date(2027, 1, 2))
        );
        assert_eq!(next_due(&count, date(2027, 1, 2), 2), None);
        let until = SeriesRule {
            ends: TaskRepeatEnd::OnDate,
            ends_on: Some(date(2027, 1, 2)),
            ..rule(TaskRepeatFrequency::Daily)
        };
        assert_eq!(
            next_due(&until, date(2027, 1, 1), 1),
            Some(date(2027, 1, 2))
        );
        assert_eq!(next_due(&until, date(2027, 1, 2), 2), None);
    }

    #[test]
    fn repeat_input_is_checked() {
        let mut problems = Vec::new();
        check(
            &TaskRepeatInput {
                frequency: TaskRepeatFrequency::Monthly,
                interval_days: None,
                weekdays: Vec::new(),
                month_day: None,
                ends: Some(TaskRepeatEnd::AfterCount),
                ends_after: Some(0),
                ends_on: None,
            },
            &mut problems,
        );
        assert_eq!(
            problems,
            vec![
                field_error("repeat.month_day", "REQUIRED"),
                field_error("repeat.ends_after", "OUT_OF_RANGE")
            ]
        );
    }
}
