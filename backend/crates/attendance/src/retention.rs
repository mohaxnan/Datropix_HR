//! Retention of the kept punch positions (card T-0242 slice 4, PDPL note §5, decision O3). The coordinates of a punch
//! outside every fence are kept until `purge_after` (punch day + `time.punch.position.retention_days`, 30–180) and then
//! deleted by the daily job [`PURGE_JOB`] of each company:
//!
//! - **per company, under that company's tenant context, with the worker's normal role** (`app_worker`, no
//!   BYPASSRLS, no definer function): the only role that may delete positions (migration 0078 took DELETE from the
//!   api's role);
//! - a lowered retention setting also shortens rows already kept: a row goes when `purge_after` or punch day +
//!   today's setting is before today (security H S4-5);
//! - **held rows stay**: an active legal hold of the employee (`privacy::holds`), an open correction of that work day
//!   (`time_corrections` PENDING), or an open discipline case of that day (`privacy::OpenCases`, wired from the
//!   discipline module). The day of a punch is its Saudi date; a case of the day before also holds it (a night shift
//!   that ends after midnight belongs to the day it started);
//! - every deleted id goes to the deletion ledger (ADR-0013 A1.8 + A2): an intent per employee before the delete, one
//!   outcome after the commit;
//! - one audit event per batch with counts only (no ids of people, never a coordinate).

use std::collections::BTreeMap;
use std::sync::Arc;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, Clock};
use privacy::OpenCases;
use privacy::ledger::{DeletionIntent, DeletionLedger, DeletionOutcome};
use serde_json::json;
use uuid::Uuid;

use crate::query_failed;

pub const PURGE_JOB: JobKind = JobKind::from_static("time.punch_positions.purge");
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("time.punch_positions");
/// Every night at 03:40 (Saudi time).
pub const CRON: &str = "40 3 * * *";
/// Audit action of one batch of deleted positions (counts only).
pub const POSITIONS_PURGED: Action = Action::new("time.punch_position.purge");
const ENTITY_TYPE: &str = "time_punch_position";
/// Positions deleted in one transaction.
pub const BATCH: i64 = 2000;
/// The table name written to the deletion ledger.
pub const LEDGER_TABLE: &str = "time_punch_positions";

/// The positions of one batch that may go now, with their employees. Held rows are never selected. Read after
/// [`privacy::holds::lock_company`]: a hold placed meanwhile waits for this batch's commit, and the next batch sees it.
const CANDIDATES: &str = "SELECT p.id, t.employee_id FROM time_punch_positions p \
     JOIN time_punches t ON t.tenant_id = p.tenant_id AND t.id = p.punch_id \
     CROSS JOIN LATERAL (SELECT (t.punched_at AT TIME ZONE 'Asia/Riyadh')::date AS day) d \
     WHERE p.tenant_id = $1 \
       AND (p.purge_after < $2 OR d.day + $3::int < $2) \
       AND NOT (t.employee_id = ANY($4::uuid[])) \
       AND NOT EXISTS (SELECT 1 FROM unnest($5::uuid[], $6::date[]) AS h(employee_id, day) \
                       WHERE h.employee_id = t.employee_id AND h.day IN (d.day, d.day - 1)) \
       AND NOT EXISTS (SELECT 1 FROM time_corrections c \
                       WHERE c.tenant_id = p.tenant_id AND c.employee_id = t.employee_id \
                         AND c.status = 'PENDING' AND c.work_date IN (d.day, d.day - 1)) \
     ORDER BY p.id LIMIT $7";

const DELETE: &str =
    "DELETE FROM time_punch_positions WHERE tenant_id = $1 AND id = ANY($2::uuid[]) RETURNING id";

/// What one batch did, before its commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PurgeBatch {
    /// The deleted position ids (sorted).
    pub deleted: Vec<Uuid>,
    /// The ledger intents put for them (one per employee).
    pub deletions: Vec<Uuid>,
    /// The batch was full: run another one after the commit.
    pub more: bool,
}

/// Deletes the next batch of positions that may go on `today` in the caller's transaction (commit it, then call
/// [`settle`]). The ledger intents are put BEFORE the delete; a failed put fails the batch.
pub async fn purge_batch(
    tx: &mut TenantTx,
    today: NaiveDate,
    now: DateTime<Utc>,
    cases: &dyn OpenCases,
    ledger: &dyn DeletionLedger,
) -> Result<PurgeBatch, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let retention = i32::from(tenancy::settings::punch_position_retention_days(tx).await?);
    privacy::holds::lock_company(tx).await?;
    let held = privacy::holds::held_employees(tx, today).await?;
    let case_days = cases.open_case_days(tx).await?;
    let (case_employees, case_dates): (Vec<Uuid>, Vec<NaiveDate>) = case_days
        .iter()
        .map(|case| (case.employee_id, case.day))
        .unzip();
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(CANDIDATES)
        .bind(tenant)
        .bind(today)
        .bind(retention)
        .bind(&held)
        .bind(&case_employees)
        .bind(&case_dates)
        .bind(BATCH)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("select punch positions to purge"))?;
    if rows.is_empty() {
        return Ok(PurgeBatch::default());
    }
    let more = i64::try_from(rows.len()).unwrap_or(i64::MAX) >= BATCH;
    let mut by_employee: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for (position, employee) in &rows {
        by_employee.entry(*employee).or_default().push(*position);
    }
    let mut deletions = Vec::with_capacity(by_employee.len());
    for (employee, record_ids) in by_employee {
        let intent = DeletionIntent {
            deletion_id: Uuid::now_v7(),
            tenant_id: tenant,
            person_id: employee,
            table: LEDGER_TABLE,
            record_ids,
            requested_at: now,
        };
        if let Err(error) = ledger.intent(&intent).await {
            // Nothing was deleted: the intents already put end as aborted.
            abort(ledger, &deletions).await;
            return Err(error);
        }
        deletions.push(intent.deletion_id);
    }
    let ids: Vec<Uuid> = rows.iter().map(|(position, _)| *position).collect();
    let deleted: Result<Vec<Uuid>, AppError> = sqlx::query_scalar(DELETE)
        .bind(tenant)
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("delete punch positions"));
    let mut deleted = match deleted {
        Ok(deleted) => deleted,
        Err(error) => {
            abort(ledger, &deletions).await;
            return Err(error);
        }
    };
    deleted.sort_unstable();
    let event = AuditEvent {
        action: POSITIONS_PURGED,
        entity_type: ENTITY_TYPE,
        entity_id: None,
        before: None,
        after: Some(json!({
            "deleted": deleted.len(),
            "employees": deletions.len(),
            "retention_days": retention,
        })),
    };
    if let Err(error) = audit::record(tx, &Actor::System, &RequestMeta::default(), event).await {
        abort(ledger, &deletions).await;
        return Err(error);
    }
    Ok(PurgeBatch {
        deleted,
        deletions,
        more,
    })
}

/// After the batch's COMMIT: `Ok` → every deletion confirmed. A failed COMMIT writes no outcome (it may have
/// committed; the ledger's reconciler decides from the database).
pub async fn settle(ledger: &dyn DeletionLedger, batch: &PurgeBatch) -> Result<(), AppError> {
    for deletion in &batch.deletions {
        ledger
            .outcome(*deletion, DeletionOutcome::Confirmed)
            .await?;
    }
    Ok(())
}

async fn abort(ledger: &dyn DeletionLedger, deletions: &[Uuid]) {
    for deletion in deletions {
        if ledger
            .outcome(*deletion, DeletionOutcome::Aborted)
            .await
            .is_err()
        {
            tracing::error!(%deletion, "deletion ledger: aborted outcome not written");
        }
    }
}

/// Registers the company's daily schedule if it does not exist yet (in the caller's transaction). The code that keeps
/// a position (slice 2) calls it.
pub async fn ensure_schedule(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<(), AppError> {
    if jobs::schedule_exists(tx, &SCHEDULE).await? {
        return Ok(());
    }
    let spec = ScheduleSpec {
        name: SCHEDULE,
        kind: PURGE_JOB,
        payload: json!({}),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

/// The [`PURGE_JOB`] handler: batches until none is full, each in its own transaction of the job's tenant.
#[derive(Clone)]
pub struct PurgeHandler {
    pub clock: Arc<dyn Clock>,
    pub cases: Arc<dyn OpenCases>,
    pub ledger: Arc<dyn DeletionLedger>,
}

impl JobHandler for PurgeHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let now = self.clock.now();
            let today = privacy::saudi_date(now);
            let mut deleted = 0usize;
            loop {
                let mut tx = job.begin().await?;
                let batch = purge_batch(
                    &mut tx,
                    today,
                    now,
                    self.cases.as_ref(),
                    self.ledger.as_ref(),
                )
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "punch position purge failed");
                    JobFailure::retry("punch position purge failed")
                })?;
                tx.commit().await?;
                settle(self.ledger.as_ref(), &batch).await.map_err(|_| {
                    tracing::error!("deletion ledger: confirmed outcome not written");
                    JobFailure::retry("deletion ledger outcome failed")
                })?;
                deleted += batch.deleted.len();
                if !batch.more {
                    break;
                }
            }
            tracing::info!(deleted, "punch position purge done");
            Ok(())
        })
    }
}
