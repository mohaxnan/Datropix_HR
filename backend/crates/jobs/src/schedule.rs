//! Recurring jobs per tenant (`job_schedules`). A schedule always has at most ONE queued
//! occurrence (`next_job_id`). When that job reaches a final state the worker enqueues the next
//! occurrence and moves `next_job_id` forward, only if it still points at the job that just ran
//! (compare-and-set): a job that runs again after a crash never doubles the schedule.
//!
//! Missed occurrences (worker down) are not caught up: the next run is the next cron time after
//! the moment the previous run ended. An occurrence dead-lettered by stale-claim recovery (its
//! worker died) is followed by a built-in [`SCHEDULE_ADVANCE`] job, so the chain never stops.

use chrono::{DateTime, FixedOffset, Utc};
use croner::Cron;
use croner::parser::{CronParser, Seconds};
use db::TenantTx;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::enqueue::{check_payload, insert_job};
use crate::{JobContext, JobFailure, JobKind, JobsError, Retry, ScheduleName};

/// Saudi Arabia is UTC+03:00 all year (no daylight saving time).
pub const SAUDI_UTC_OFFSET_MINUTES: i32 = 180;

/// A standard 5-field cron expression (`minute hour day-of-month month day-of-week`, POSIX/Vixie
/// meaning: Sunday = 0 or 7; when both day fields are restricted, either may match) read in a fixed
/// offset from UTC. No seconds field, no `@daily` nicknames.
#[derive(Debug, Clone)]
pub struct CronSchedule {
    expression: String,
    cron: Cron,
    offset: FixedOffset,
}

impl CronSchedule {
    /// `utc_offset_minutes` in -720..=840 (UTC-12:00 .. UTC+14:00).
    pub fn parse(expression: &str, utc_offset_minutes: i32) -> Result<Self, JobsError> {
        let fields: Vec<&str> = expression.split_whitespace().collect();
        if fields.len() != 5 || fields.iter().any(|field| field.starts_with('@')) {
            return Err(JobsError::InvalidCron);
        }
        if !(-720..=840).contains(&utc_offset_minutes) {
            return Err(JobsError::InvalidCron);
        }
        let offset =
            FixedOffset::east_opt(utc_offset_minutes * 60).ok_or(JobsError::InvalidCron)?;
        let normalized = fields.join(" ");
        let cron = CronParser::builder()
            .seconds(Seconds::Disallowed)
            .build()
            .parse(&normalized)
            .map_err(|_| JobsError::InvalidCron)?;
        Ok(CronSchedule {
            expression: normalized,
            cron,
            offset,
        })
    }

    /// The expression in Saudi time (UTC+03:00).
    pub fn saudi(expression: &str) -> Result<Self, JobsError> {
        Self::parse(expression, SAUDI_UTC_OFFSET_MINUTES)
    }

    pub fn expression(&self) -> &str {
        &self.expression
    }

    pub fn utc_offset_minutes(&self) -> i32 {
        self.offset.local_minus_utc() / 60
    }

    /// The first occurrence strictly after `after`.
    pub fn next_after(&self, after: DateTime<Utc>) -> Result<DateTime<Utc>, JobsError> {
        let local = after.with_timezone(&self.offset);
        self.cron
            .find_next_occurrence(&local, false)
            .map(|next| next.with_timezone(&Utc))
            .map_err(|_| JobsError::NoNextOccurrence)
    }
}

impl PartialEq for CronSchedule {
    fn eq(&self, other: &Self) -> bool {
        self.expression == other.expression && self.offset == other.offset
    }
}

/// A recurring job of one tenant.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleSpec {
    pub name: ScheduleName,
    pub kind: JobKind,
    /// Ids and codes only (no personal data).
    pub payload: Value,
    pub cron: CronSchedule,
    /// Retry policy of every occurrence.
    pub retry: Retry,
}

/// Whether the tenant has a schedule with this name (enabled or not). Lets a module register its
/// schedule lazily without rewriting it on every call.
pub async fn schedule_exists(tx: &mut TenantTx, name: &ScheduleName) -> Result<bool, JobsError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM job_schedules WHERE tenant_id = $1 AND name = $2)",
    )
    .bind(tenant)
    .bind(name.as_str())
    .fetch_one(&mut **tx)
    .await?)
}

/// When the tenant's schedule with this name was first registered (None = no such schedule). Lets a
/// module date what its schedule covers when an older payload lacks that date.
pub async fn schedule_created_at(
    tx: &mut TenantTx,
    name: &ScheduleName,
) -> Result<Option<DateTime<Utc>>, JobsError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    Ok(sqlx::query_scalar(
        "SELECT created_at FROM job_schedules WHERE tenant_id = $1 AND name = $2",
    )
    .bind(tenant)
    .bind(name.as_str())
    .fetch_optional(&mut **tx)
    .await?)
}

/// Creates the schedule, or updates and re-enables an existing one with the same name, in the
/// caller's transaction. Returns the schedule id.
///
/// When the schedule has no queued occurrence (new, or its chain stopped while disabled) the next
/// occurrence after `now` is enqueued. An occurrence that is ALREADY queued keeps its time and
/// payload: a changed expression or payload applies from the occurrence after it.
pub async fn upsert_schedule(
    tx: &mut TenantTx,
    spec: &ScheduleSpec,
    now: DateTime<Utc>,
) -> Result<Uuid, JobsError> {
    check_payload(&spec.payload)?;
    let max_attempts = spec.retry.max_attempts()?;
    let tenant = *tx.tenant().tenant_id.as_uuid();

    // T-0140 (UAT L9): two first reads of a company (e.g. the Today board's parallel calls after
    // sign-in) both found no schedule and both inserted it; the loser got 23505 → 409 on a READ.
    // One transaction-scoped lock per (tenant, schedule) makes the second wait and then see the
    // committed row (READ COMMITTED: the SELECT below takes a fresh snapshot).
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text || '/' || $2, 0))")
        .bind(tenant)
        .bind(spec.name.as_str())
        .execute(&mut **tx)
        .await?;

    let existing: Option<(Uuid, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT s.id, s.next_job_id, (j.id IS NOT NULL AND j.outcome IS NULL) AS queued \
         FROM job_schedules AS s \
         LEFT JOIN jobs AS j ON j.tenant_id = s.tenant_id AND j.id = s.next_job_id \
         WHERE s.tenant_id = $1 AND s.name = $2 FOR UPDATE OF s",
    )
    .bind(tenant)
    .bind(spec.name.as_str())
    .fetch_optional(&mut **tx)
    .await?;

    let queued_next = existing.as_ref().is_some_and(|(_, _, queued)| *queued);
    let next = if queued_next {
        None
    } else {
        let run_at = spec.cron.next_after(now)?;
        let job_id = insert_job(
            tx,
            tenant,
            &spec.kind,
            &spec.payload,
            Some(run_at),
            max_attempts,
        )
        .await?;
        Some((job_id, run_at))
    };

    let saved = match existing {
        Some((id, _, _)) => {
            sqlx::query(
                "UPDATE job_schedules SET kind = $3, payload = $4, cron = $5, \
                 utc_offset_minutes = $6, max_attempts = $7, enabled = true, \
                 next_job_id = COALESCE($8, next_job_id), next_run_at = COALESCE($9, next_run_at) \
                 WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tenant)
            .bind(id)
            .bind(spec.kind.as_str())
            .bind(&spec.payload)
            .bind(spec.cron.expression())
            .bind(spec.cron.utc_offset_minutes())
            .bind(max_attempts)
            .bind(next.map(|(job_id, _)| job_id))
            .bind(next.map(|(_, run_at)| run_at))
            .execute(&mut **tx)
            .await?;
            Ok(id)
        }
        None => sqlx::query_scalar(
            "INSERT INTO job_schedules (tenant_id, name, kind, payload, cron, utc_offset_minutes, \
             max_attempts, next_job_id, next_run_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
        )
        .bind(tenant)
        .bind(spec.name.as_str())
        .bind(spec.kind.as_str())
        .bind(&spec.payload)
        .bind(spec.cron.expression())
        .bind(spec.cron.utc_offset_minutes())
        .bind(max_attempts)
        .bind(next.map(|(job_id, _)| job_id))
        .bind(next.map(|(_, run_at)| run_at))
        .fetch_one(&mut **tx)
        .await
        .map_err(JobsError::from),
    };
    match saved {
        Err(error) if error.sqlstate().as_deref() == Some("23505") => Err(JobsError::Conflict),
        other => other,
    }
}

/// Switches a schedule off. Its queued occurrence is skipped when it comes due (the worker checks
/// `enabled` before running it) and the chain stops. `upsert_schedule` switches it on again.
pub async fn disable_schedule(tx: &mut TenantTx, name: &ScheduleName) -> Result<(), JobsError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let updated =
        sqlx::query("UPDATE job_schedules SET enabled = false WHERE tenant_id = $1 AND name = $2")
            .bind(tenant)
            .bind(name.as_str())
            .execute(&mut **tx)
            .await?;
    if updated.rows_affected() == 0 {
        return Err(JobsError::NotFound);
    }
    Ok(())
}

/// Built-in job kind: advance the schedule whose queued occurrence was dead-lettered by stale-claim
/// recovery (`jobs_recover_stale` enqueues it in the same transaction; it cannot compute cron
/// times in SQL). Without it a scheduled run that dies with its worker would stop the chain.
pub const SCHEDULE_ADVANCE: JobKind = JobKind::from_static("jobs.schedule.advance");

#[derive(Deserialize)]
struct AdvanceRef {
    job_id: Uuid,
}

/// `jobs.schedule.advance`: returns the occurrence to advance from. Only a job that already reached
/// a final state qualifies, so this kind can never double a schedule whose occurrence is still
/// queued or running. The advance itself commits with `jobs_finish` of this job (worker `finish`),
/// and the compare-and-set in [`advance_schedule`] makes a re-run a no-op.
pub(crate) async fn advance_target(job: &JobContext) -> Result<Uuid, JobFailure> {
    let AdvanceRef { job_id } = job.payload_as()?;
    let tenant = *job.tenant.tenant_id.as_uuid();
    let mut tx = job.begin().await?;
    let finished: Option<bool> =
        sqlx::query_scalar("SELECT outcome IS NOT NULL FROM jobs WHERE tenant_id = $1 AND id = $2")
            .bind(tenant)
            .bind(job_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db::DbError::from)?;
    tx.commit().await?;
    match finished {
        Some(true) => Ok(job_id),
        Some(false) => Err(JobFailure::permanent(
            "schedule advance: the occurrence is not final",
        )),
        None => Err(JobFailure::permanent(
            "schedule advance: occurrence not found",
        )),
    }
}

/// Worker side: `finished_job` reached a final state. If it is the queued occurrence of an enabled
/// schedule, enqueue the next one and move the schedule forward. Returns the new job id.
pub(crate) async fn advance_schedule(
    conn: &mut PgConnection,
    tenant: Uuid,
    finished_job: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<Uuid>, JobsError> {
    let row: Option<(Uuid, String, Value, String, i32, i32, bool)> = sqlx::query_as(
        "SELECT id, kind, payload, cron, utc_offset_minutes, max_attempts, enabled \
         FROM job_schedules WHERE tenant_id = $1 AND next_job_id = $2 FOR UPDATE",
    )
    .bind(tenant)
    .bind(finished_job)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((id, kind, payload, cron, offset, max_attempts, enabled)) = row else {
        return Ok(None);
    };
    if !enabled {
        return Ok(None);
    }
    let kind = JobKind::parse(&kind)?;
    let run_at = CronSchedule::parse(&cron, offset)?.next_after(now)?;
    let job_id = insert_job(conn, tenant, &kind, &payload, Some(run_at), max_attempts).await?;
    sqlx::query(
        "UPDATE job_schedules SET next_job_id = $3, next_run_at = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(job_id)
    .bind(run_at)
    .execute(&mut *conn)
    .await?;
    Ok(Some(job_id))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).single().unwrap()
    }

    #[test]
    fn daily_at_two_saudi_time_is_23_00_utc() {
        let schedule = CronSchedule::saudi("0 2 * * *").unwrap();
        assert_eq!(
            schedule.next_after(utc(2026, 12, 11, 10, 0)).unwrap(),
            utc(2026, 12, 11, 23, 0)
        );
        // Strictly after: an occurrence exactly at `after` is skipped.
        assert_eq!(
            schedule.next_after(utc(2026, 12, 11, 23, 0)).unwrap(),
            utc(2026, 12, 12, 23, 0)
        );
    }

    #[test]
    fn sunday_is_zero_and_seven_as_in_posix_cron() {
        // 2026-12-13 is a Sunday.
        let zero = CronSchedule::parse("30 6 * * 0", 0).unwrap();
        let seven = CronSchedule::parse("30 6 * * 7", 0).unwrap();
        let after = utc(2026, 12, 11, 0, 0);
        assert_eq!(zero.next_after(after).unwrap(), utc(2026, 12, 13, 6, 30));
        assert_eq!(seven.next_after(after).unwrap(), utc(2026, 12, 13, 6, 30));
    }

    #[test]
    fn only_five_field_expressions_are_accepted() {
        for invalid in [
            "",
            "* * * *",
            "0 * * * * *",
            "@daily",
            "@daily * * * *",
            "61 * * * *",
            "* 24 * * *",
            "not a cron at all",
        ] {
            assert!(
                matches!(CronSchedule::parse(invalid, 0), Err(JobsError::InvalidCron)),
                "{invalid}"
            );
        }
        assert!(CronSchedule::parse("*/15  8-17 * * 0-4", 180).is_ok());
    }

    #[test]
    fn offset_is_bounded_and_kept() {
        assert!(CronSchedule::parse("0 0 * * *", -721).is_err());
        assert!(CronSchedule::parse("0 0 * * *", 841).is_err());
        let schedule = CronSchedule::parse("0  0 * * *", -300).unwrap();
        assert_eq!(schedule.utc_offset_minutes(), -300);
        assert_eq!(schedule.expression(), "0 0 * * *");
    }
}
