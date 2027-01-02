//! The daily alert job (card T-0119): `today.alerts.generate`, scheduled per company as
//! `today.alerts.daily` at 05:00 Saudi time (registered on the board's first use). One run:
//!
//! 1. computes the alerts that apply TODAY — for every ACTIVE employee (the job sees the whole
//!    company; the board filters by the reader's scope):
//!    - `DOCUMENT_EXPIRING` — identity document expiring within 90 days (buckets 90 / 60 / 30 / 0 =
//!      expired);
//!    - `CONTRACT_ENDING` — end of the latest fixed-term contract within 90 days (90 / 60 / 30 / 0 =
//!      ended while the employee is still active);
//!    - `PROBATION_ENDING` — end of probation within 30 days (30 / 7; never after it passed);
//!    - `APPROVAL_OVERDUE` — an approval step past its due time (0);
//! 2. inserts each one once (`UNIQUE (kind, subject, threshold)`), so a re-run adds nothing;
//! 3. deletes every alert that no longer applies: record gone or changed (renewed document,
//!    decided request), or a lower bucket reached (the 30-day alert replaces the 60-day one, so a
//!    user who dismissed the 60-day alert is told again at 30). Receipts go with their alert.
//!
//! Rows carry ids, codes and dates only.

use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, Clock};
use people::insights::{ContractDateKind, EmployeeScope};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::alerts::AlertKind;
use crate::query_failed;

/// The job kind of one run.
pub const GENERATE_JOB: JobKind = JobKind::from_static("today.alerts.generate");
/// The company's daily schedule.
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("today.alerts.daily");
/// Every day at 05:00 Saudi time.
pub const CRON: &str = "0 5 * * *";

/// Days before expiry: 90, 60, 30, and 0 = expired.
pub const DOCUMENT_THRESHOLDS: &[i32] = &[90, 60, 30, 0];
/// Days before the end of a fixed-term contract.
pub const CONTRACT_THRESHOLDS: &[i32] = &[90, 60, 30, 0];
/// Days before the end of probation (no alert once it passed).
pub const PROBATION_THRESHOLDS: &[i32] = &[30, 7];
/// A contract that ended up to this many days ago while the employee is still active.
const CONTRACT_LOOKBACK_DAYS: u64 = 365;

/// What one run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Generated {
    /// Alerts that apply today.
    pub current: usize,
    /// New rows written by this run.
    pub created: u64,
    /// Rows removed because they no longer apply.
    pub removed: u64,
}

/// The bucket a date `days_left` away falls in: the smallest threshold that is not below
/// `days_left`. `None` when it is further away than every threshold, or already passed and the
/// thresholds have no 0.
pub fn bucket(days_left: i64, thresholds: &[i32]) -> Option<i32> {
    if days_left < 0 && !thresholds.contains(&0) {
        return None;
    }
    let days_left = days_left.max(0);
    thresholds
        .iter()
        .copied()
        .filter(|threshold| i64::from(*threshold) >= days_left)
        .min()
}

/// One alert that applies today.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    kind: AlertKind,
    threshold_days: i32,
    employee_id: Option<Uuid>,
    subject_id: Uuid,
    detail_code: Option<&'static str>,
    due_date: NaiveDate,
}

/// Registers the company's daily schedule if it does not exist yet (in the caller's transaction).
pub async fn ensure_schedule(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<(), AppError> {
    // T-0156: the board called this on every read. Once this process has SEEN the schedule (a
    // committed row: it is visible in the snapshot before this transaction wrote anything), it is
    // remembered per tenant and not read again. Schedules are never deleted, so the answer cannot
    // go stale; the set holds tenant ids only (no data), and a new process starts empty.
    let tenant = *tx.tenant().tenant_id.as_uuid();
    if registered(tenant) {
        return Ok(());
    }
    if jobs::schedule_exists(tx, &SCHEDULE).await? {
        remember(tenant);
        return Ok(());
    }
    let spec = ScheduleSpec {
        name: SCHEDULE,
        kind: GENERATE_JOB,
        payload: json!({}),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

static REGISTERED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<Uuid>>> =
    std::sync::LazyLock::new(Default::default);

fn registered(tenant: Uuid) -> bool {
    REGISTERED
        .lock()
        .map(|set| set.contains(&tenant))
        .unwrap_or(false)
}

fn remember(tenant: Uuid) {
    if let Ok(mut set) = REGISTERED.lock() {
        set.insert(tenant);
    }
}

/// One run for the transaction's tenant at `now` (see the module docs).
pub async fn generate(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<Generated, AppError> {
    let today = approvals::saudi_date(now);
    let mut wanted = Vec::new();

    for document in people::insights::expiring_documents(
        tx,
        &EmployeeScope::All,
        today,
        DOCUMENT_THRESHOLDS[0],
        None,
    )
    .await?
    {
        if let Some(threshold) = bucket(i64::from(document.days_left), DOCUMENT_THRESHOLDS) {
            wanted.push(Wanted {
                kind: AlertKind::DocumentExpiring,
                threshold_days: threshold,
                employee_id: Some(document.employee_id),
                subject_id: document.document_id,
                detail_code: Some(document.document_type.db_value()),
                due_date: document.expiry_date.civil_date().as_naive(),
            });
        }
    }

    let from = today
        .checked_sub_days(Days::new(CONTRACT_LOOKBACK_DAYS))
        .unwrap_or(today);
    let to = today
        .checked_add_days(Days::new(
            u64::try_from(CONTRACT_THRESHOLDS[0]).unwrap_or(90),
        ))
        .unwrap_or(today);
    for date in people::insights::contract_dates(tx, &EmployeeScope::All, today, from, to).await? {
        let (kind, thresholds) = match date.kind {
            ContractDateKind::ContractEnd => (AlertKind::ContractEnding, CONTRACT_THRESHOLDS),
            ContractDateKind::ProbationEnd => (AlertKind::ProbationEnding, PROBATION_THRESHOLDS),
        };
        if let Some(threshold) = bucket(i64::from(date.days_left), thresholds) {
            wanted.push(Wanted {
                kind,
                threshold_days: threshold,
                employee_id: Some(date.employee.id),
                subject_id: date.contract_id,
                detail_code: None,
                due_date: date.date.as_naive(),
            });
        }
    }

    let overdue = approvals::requests::overdue(tx, now).await?;
    let subjects: Vec<Uuid> = overdue.iter().map(|request| request.subject_ref).collect();
    let employees: BTreeSet<Uuid> = people::insights::employee_refs(tx, &subjects)
        .await?
        .into_iter()
        .map(|employee| employee.id)
        .collect();
    for request in overdue {
        wanted.push(Wanted {
            kind: AlertKind::ApprovalOverdue,
            threshold_days: 0,
            employee_id: (!request.untold && employees.contains(&request.subject_ref))
                .then_some(request.subject_ref),
            subject_id: request.request_id,
            detail_code: None,
            due_date: request.due_date,
        });
    }

    let tenant = *tx.tenant().tenant_id.as_uuid();
    let mut created = 0;
    for alert in &wanted {
        created += sqlx::query(
            "INSERT INTO today_alerts (tenant_id, kind, threshold_days, employee_id, subject_id, detail_code, due_date) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (tenant_id, kind, subject_id, threshold_days) DO NOTHING",
        )
        .bind(tenant)
        .bind(alert.kind.db_value())
        .bind(alert.threshold_days)
        .bind(alert.employee_id)
        .bind(alert.subject_id)
        .bind(alert.detail_code)
        .bind(alert.due_date)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("insert alert"))?
        .rows_affected();
    }

    let kinds: Vec<&str> = wanted.iter().map(|alert| alert.kind.db_value()).collect();
    let subject_ids: Vec<Uuid> = wanted.iter().map(|alert| alert.subject_id).collect();
    let thresholds: Vec<i32> = wanted.iter().map(|alert| alert.threshold_days).collect();
    let due_dates: Vec<NaiveDate> = wanted.iter().map(|alert| alert.due_date).collect();
    let removed = sqlx::query(
        "DELETE FROM today_alerts a WHERE a.tenant_id = $1 AND NOT EXISTS ( \
           SELECT 1 FROM unnest($2::text[], $3::uuid[], $4::integer[], $5::date[]) \
             AS w (kind, subject_id, threshold_days, due_date) \
           WHERE w.kind = a.kind AND w.subject_id = a.subject_id \
             AND w.threshold_days = a.threshold_days AND w.due_date = a.due_date)",
    )
    .bind(tenant)
    .bind(&kinds)
    .bind(&subject_ids)
    .bind(&thresholds)
    .bind(&due_dates)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("remove stale alerts"))?
    .rows_affected();

    Ok(Generated {
        current: wanted.len(),
        created,
        removed,
    })
}

/// The [`GENERATE_JOB`] handler (registered in `bins/worker`).
#[derive(Clone)]
pub struct GenerateHandler {
    clock: Arc<dyn Clock>,
    decide_guards: Vec<Arc<dyn approvals::DecideGuard>>,
}

impl GenerateHandler {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        GenerateHandler {
            clock,
            decide_guards: Vec::new(),
        }
    }

    /// A module that lets some people approve its requests and not others: who cannot is not reminded (wired by the composition root).
    pub fn with_decide_guard(mut self, guard: Arc<dyn approvals::DecideGuard>) -> Self {
        self.decide_guards.push(guard);
        self
    }

    /// One run in the job's tenant (also used by tests and the demo seed): the board alerts, then
    /// the proactive-alert notifications of the same day (T-0130), in one transaction.
    pub async fn run_once(&self, job: &JobContext) -> Result<Generated, JobFailure> {
        let mut tx = job.begin().await?;
        let now = self.clock.now();
        let generated = generate(&mut tx, now)
            .await
            .map_err(|_| JobFailure::retry("today alerts could not be generated"))?;
        let scanned = crate::notify::scan(&mut tx, &self.decide_guards, now)
            .await
            .map_err(|_| JobFailure::retry("alert notifications could not be written"))?;
        tx.commit().await?;
        tracing::info!(
            current = generated.current,
            created = generated.created,
            removed = generated.removed,
            notified_alerts = scanned.alerts,
            notifications_created = scanned.created,
            "today alerts generated"
        );
        Ok(generated)
    }
}

impl JobHandler for GenerateHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { self.run_once(job).await.map(|_| ()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets() {
        assert_eq!(bucket(120, DOCUMENT_THRESHOLDS), None);
        assert_eq!(bucket(90, DOCUMENT_THRESHOLDS), Some(90));
        assert_eq!(bucket(61, DOCUMENT_THRESHOLDS), Some(90));
        assert_eq!(bucket(60, DOCUMENT_THRESHOLDS), Some(60));
        assert_eq!(bucket(31, DOCUMENT_THRESHOLDS), Some(60));
        assert_eq!(bucket(1, DOCUMENT_THRESHOLDS), Some(30));
        assert_eq!(bucket(0, DOCUMENT_THRESHOLDS), Some(0));
        assert_eq!(bucket(-40, DOCUMENT_THRESHOLDS), Some(0));
        // Probation: 30 / 7, nothing once it passed.
        assert_eq!(bucket(31, PROBATION_THRESHOLDS), None);
        assert_eq!(bucket(8, PROBATION_THRESHOLDS), Some(30));
        assert_eq!(bucket(7, PROBATION_THRESHOLDS), Some(7));
        assert_eq!(bucket(0, PROBATION_THRESHOLDS), Some(7));
        assert_eq!(bucket(-1, PROBATION_THRESHOLDS), None);
    }

    #[test]
    fn the_schedule_parses() {
        assert!(CronSchedule::saudi(CRON).is_ok());
        assert!(jobs::is_valid_name(SCHEDULE.as_str()));
        assert!(jobs::is_valid_name(GENERATE_JOB.as_str()));
    }
}
