//! The worker's side: [`ScanHandler`] decides a quarantined file, [`SweepHandler`] closes an
//! abandoned upload, removes a file no request took, and deletes bytes nobody may reach any more. Both are idempotent: they read
//! the state under the row lock, and a repeated run changes nothing. No database connection is
//! held while storage or the scanner works.

use std::sync::Arc;

use ::jobs::{BoxFuture, JobContext, JobFailure, JobHandler};
use audit::{Actor, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, TimeDelta, Utc};
use kernel::AppError;
use serde::Deserialize;
use uuid::Uuid;

use crate::model::FileStatus;
use crate::query_failed;
use crate::scan::{Scanner, Verdict};
use crate::service::{ABANDONED_AFTER_HOURS, Backend};
use crate::storage::Storage;
use crate::store::{self, FileRow};

#[derive(Debug, Deserialize)]
struct Payload {
    file_id: Uuid,
}

fn retry(_: AppError) -> JobFailure {
    JobFailure::retry("files: a statement failed")
}

/// Handles [`crate::SCAN_JOB`].
#[derive(Clone)]
pub struct ScanHandler {
    pub backend: Backend,
    pub scanner: Arc<dyn Scanner>,
}

impl JobHandler for ScanHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(self.scan(job))
    }
}

impl ScanHandler {
    async fn scan(&self, job: &JobContext) -> Result<(), JobFailure> {
        let Payload { file_id } = job.payload_as()?;
        match self.verdict(job, file_id).await {
            Ok(None) => Ok(()),
            Ok(Some(verdict)) => self.decide(job, file_id, verdict).await,
            // The last try: say so on the screen instead of "being checked" for ever.
            Err(_) if job.attempt >= job.max_attempts => {
                self.decide(job, file_id, Verdict::Undecided).await
            }
            Err(failure) => Err(failure),
        }
    }

    /// `None` = nothing to decide (removed or decided meanwhile).
    async fn verdict(
        &self,
        job: &JobContext,
        file_id: Uuid,
    ) -> Result<Option<Verdict>, JobFailure> {
        let mut tx = job.begin().await?;
        let row = quarantined(&mut tx, file_id).await?;
        tx.commit().await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let sealed = self
            .backend
            .storage
            .get(job.tenant.tenant_id, file_id)
            .await
            .map_err(|_| JobFailure::retry("files: storage did not answer"))?;
        let mut tx = job.begin().await?;
        let bytes = self
            .backend
            .unseal(&mut tx, &row, &sealed)
            .await
            .map_err(|_| JobFailure::retry("files: the stored file cannot be read"))?;
        tx.commit().await?;
        self.scanner
            .scan(&bytes)
            .await
            .map(Some)
            .map_err(|_| JobFailure::retry("files: the scanner did not answer"))
    }

    async fn decide(
        &self,
        job: &JobContext,
        file_id: Uuid,
        verdict: Verdict,
    ) -> Result<(), JobFailure> {
        let status = match verdict {
            Verdict::Clean => FileStatus::Clean,
            Verdict::Infected => FileStatus::Infected,
            Verdict::Undecided => FileStatus::ScanFailed,
        };
        let mut tx = job.begin().await?;
        let Some(row) = quarantined(&mut tx, file_id).await? else {
            return Ok(());
        };
        sqlx::query(
            "UPDATE files SET status = $3, scanned_at = now(), scanner = $4 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(job.tenant.tenant_id.as_uuid())
        .bind(file_id)
        .bind(status.db_value())
        .bind(self.scanner.code())
        .execute(&mut *tx)
        .await
        .map_err(query_failed("record verdict"))
        .map_err(retry)?;
        if status == FileStatus::Infected {
            store::enqueue_sweep(&mut tx, file_id, None)
                .await
                .map_err(retry)?;
        }
        store::record_event(
            &mut tx,
            &Actor::System,
            &RequestMeta::default(),
            store::SCAN,
            file_id,
            Some(row.facts(FileStatus::Quarantined)),
            Some(row.facts(status)),
        )
        .await
        .map_err(retry)?;
        tx.commit().await?;
        tracing::info!(file_id = %file_id, status = status.db_value(), "file checked");
        Ok(())
    }
}

async fn quarantined(tx: &mut db::TenantTx, file_id: Uuid) -> Result<Option<FileRow>, JobFailure> {
    let row = store::lock(tx, file_id).await.map_err(retry)?;
    Ok(row.filter(|row| row.status() == FileStatus::Quarantined))
}

/// Handles [`crate::SWEEP_JOB`].
#[derive(Debug, Clone)]
pub struct SweepHandler {
    pub storage: Storage,
}

impl JobHandler for SweepHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(self.sweep(job))
    }
}

impl SweepHandler {
    async fn sweep(&self, job: &JobContext) -> Result<(), JobFailure> {
        let Payload { file_id } = job.payload_as()?;
        if !start_purge(job, file_id).await? {
            return Ok(());
        }
        // From here on the decision is stored; deleting twice is harmless.
        let deleted = self.storage.delete(job.tenant.tenant_id, file_id).await;
        if deleted.is_ok() {
            return finish_purge(job, file_id).await;
        }
        if job.attempt < job.max_attempts {
            return Err(JobFailure::retry("files: storage did not answer"));
        }
        // Never give up on bytes that must go: a new job in an hour.
        let mut tx = job.begin().await?;
        store::enqueue_sweep(&mut tx, file_id, Some(Utc::now() + TimeDelta::hours(1)))
            .await
            .map_err(retry)?;
        tx.commit().await?;
        Ok(())
    }
}

/// Closes an abandoned upload, then decides whether the bytes go now. `false` = not now.
async fn start_purge(job: &JobContext, file_id: Uuid) -> Result<bool, JobFailure> {
    let tenant = job.tenant.tenant_id;
    let mut tx = job.begin().await?;
    sqlx::query("DELETE FROM file_links WHERE tenant_id = $1 AND expires_at < now()")
        .bind(tenant.as_uuid())
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete expired links"))
        .map_err(retry)?;
    let Some(row) = store::lock(&mut tx, file_id).await.map_err(retry)? else {
        tx.commit().await?;
        return Ok(false);
    };
    if row.purge_started_at.is_some() {
        tx.commit().await?;
        return Ok(true);
    }
    let unreachable = match row.status() {
        FileStatus::Removed | FileStatus::Infected => true,
        // The bytes never came, or they came and the request they were meant for was never sent.
        status if status == FileStatus::AwaitingUpload || row.is_unsent() => {
            close_if_abandoned(&mut tx, &row).await?
        }
        _ => false,
    };
    let free_from = row.retain_until.and_then(day_after);
    let now = Utc::now();
    let go = match free_from {
        _ if !unreachable => false,
        // The end of a hold queues this job again (lifecycle::set_legal_hold).
        _ if row.legal_hold => false,
        Some(free_from) if now < free_from => {
            store::enqueue_sweep(&mut tx, file_id, Some(free_from))
                .await
                .map_err(retry)?;
            false
        }
        _ => true,
    };
    if go {
        sqlx::query("UPDATE files SET purge_started_at = now() WHERE tenant_id = $1 AND id = $2")
            .bind(tenant.as_uuid())
            .bind(file_id)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("start purge"))
            .map_err(retry)?;
    }
    tx.commit().await?;
    Ok(go)
}

/// The bytes never arrived, or no record took the file, within a day: the file is closed. `true` =
/// closed now.
async fn close_if_abandoned(tx: &mut db::TenantTx, row: &FileRow) -> Result<bool, JobFailure> {
    let tenant = store::tenant_of(tx);
    let abandoned: bool = sqlx::query_scalar(
        "SELECT created_at < now() - make_interval(hours => $3) FROM files WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(row.id)
    .bind(ABANDONED_AFTER_HOURS)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("age of upload"))
    .map_err(retry)?;
    if abandoned {
        store::mark_removed(tx, row.id, None).await.map_err(retry)?;
        store::record_event(
            tx,
            &Actor::System,
            &RequestMeta::default(),
            store::REMOVE,
            row.id,
            Some(row.facts(row.status())),
            Some(row.facts(FileStatus::Removed)),
        )
        .await
        .map_err(retry)?;
    }
    Ok(abandoned)
}

/// The first moment after the last day of retention in Saudi Arabia (UTC+3, no summer time).
fn day_after(retain_until: NaiveDate) -> Option<DateTime<Utc>> {
    let next_day = retain_until.checked_add_days(Days::new(1))?;
    Some(next_day.and_hms_opt(0, 0, 0)?.and_utc() - TimeDelta::hours(3))
}

async fn finish_purge(job: &JobContext, file_id: Uuid) -> Result<(), JobFailure> {
    let mut tx = job.begin().await?;
    let row = store::lock(&mut tx, file_id).await.map_err(retry)?;
    let Some(row) = row.filter(|row| row.purged_at.is_none()) else {
        return Ok(());
    };
    sqlx::query("UPDATE files SET purged_at = now() WHERE tenant_id = $1 AND id = $2")
        .bind(job.tenant.tenant_id.as_uuid())
        .bind(file_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("finish purge"))
        .map_err(retry)?;
    store::record_event(
        &mut tx,
        &Actor::System,
        &RequestMeta::default(),
        store::PURGE,
        file_id,
        None,
        Some(row.facts(row.status())),
    )
    .await
    .map_err(retry)?;
    tx.commit().await?;
    tracing::info!(file_id = %file_id, "file content deleted");
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn retention_ends_after_the_last_saudi_day() {
        let last_day = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        assert_eq!(
            day_after(last_day),
            Some(Utc.with_ymd_and_hms(2026, 12, 31, 21, 0, 0).unwrap())
        );
    }
}
