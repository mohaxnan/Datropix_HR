//! The outbox of notice e-mails (card T-0173 S2, migration 0095): one `email_outbox` row per mail to one
//! member, its notifications in `email_outbox_items` (UNIQUE per notification: at most one mail per notice,
//! E2), the delivery states of E10 and the retry rule of D1.
//!
//! The row holds codes only: why it is sent, the count per notice kind, the state, the result code and the
//! SMTP reply code. No address, subject, body or server reply text is ever stored (E1, s727-10).

use std::time::Duration;

use db::TenantTx;
use jobs::{CronSchedule, JobKind, NewJob, Retry, ScheduleName, ScheduleSpec};
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{NotificationKind, query_failed};

/// Sends one outbox row (payload `{outbox_id}`). Runs once per job (`Retry::Never`): a mail is an
/// external write; a retry allowed by D1 is a NEW job with `run_at` ([`RETRY_DELAYS`]).
pub const DELIVER_JOB: JobKind = JobKind::from_static("alerts.email.deliver");
/// Collects the new notices of a company into mails (per-company schedule [`COLLECT_SCHEDULE`]).
pub const COLLECT_JOB: JobKind = JobKind::from_static("alerts.email.collect");
pub const COLLECT_SCHEDULE: ScheduleName = ScheduleName::from_static("alerts.email.collect");
/// Every minute (E5).
pub const COLLECT_CRON: &str = "* * * * *";
/// Builds the daily and weekly digests of a company (slice 3, per-company schedule [`DIGEST_SCHEDULE`]).
pub const DIGEST_JOB: JobKind = JobKind::from_static("alerts.email.digest");
pub const DIGEST_SCHEDULE: ScheduleName = ScheduleName::from_static("alerts.email.digest");
/// Every quarter hour: a run finds the digest time that passed last (the company's hour, in its time zone)
/// and builds the mails of that period once; a run that was missed is made up by the next one. A fixed
/// quarter-hour beat needs no new schedule when HR changes the hour or the day.
pub const DIGEST_CRON: &str = "*/15 * * * *";

/// D1 (orch 2026-12-26, ADR-0010 amendment): a mail the server refused BEFORE it received the content
/// did not happen and is tried again after these waits; after the last one it is `FAILED`.
pub const RETRY_DELAYS: [Duration; 5] = [
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(30 * 60),
    Duration::from_secs(2 * 60 * 60),
    Duration::from_secs(6 * 60 * 60),
];

/// Attempts in total: the first and one per [`RETRY_DELAYS`] entry.
pub const MAX_ATTEMPTS: i16 = 1 + RETRY_DELAYS.len() as i16;

/// A `SENDING` row older than this lost its worker mid-send: `OUTCOME_UNKNOWN` (never sent again by the
/// system). Longer than every SMTP wait of one attempt together.
pub const STALE_SENDING_MINUTES: i32 = 15;

/// A `QUEUED` row whose attempt is overdue this long lost its job (a worker stopped before it began):
/// the collector queues a new job. A second job for the same row does nothing (the row is claimed once).
pub const OVERDUE_QUEUED_MINUTES: i32 = 10;

/// Why a mail is sent (`email_outbox.purpose`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmailPurpose {
    /// New notices of one person (INSTANT mode, grouped per minute).
    Notice,
    /// The daily or weekly digest (slice 3).
    Digest,
    /// The test mail of the settings page.
    Test,
}

impl EmailPurpose {
    pub const fn db_value(self) -> &'static str {
        match self {
            EmailPurpose::Notice => "NOTICE",
            EmailPurpose::Digest => "DIGEST",
            EmailPurpose::Test => "TEST",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [
            EmailPurpose::Notice,
            EmailPurpose::Digest,
            EmailPurpose::Test,
        ]
        .into_iter()
        .find(|purpose| purpose.db_value() == value)
    }
}

/// The delivery state (E10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmailStatus {
    /// Waiting for its (next) attempt.
    Queued,
    /// The worker is talking to the mail server.
    Sending,
    /// The server accepted the message.
    Sent,
    /// Not delivered, and not tried again by the system.
    Failed,
    /// The connection broke after the content went out: it may have been delivered. Never sent again by
    /// the system; HR may send it again.
    OutcomeUnknown,
    /// Nothing to send (the member is no longer active, e-mail was switched off, …).
    Skipped,
    /// The member's address is suppressed.
    Suppressed,
}

impl EmailStatus {
    pub const ALL: [EmailStatus; 7] = [
        EmailStatus::Queued,
        EmailStatus::Sending,
        EmailStatus::Sent,
        EmailStatus::Failed,
        EmailStatus::OutcomeUnknown,
        EmailStatus::Skipped,
        EmailStatus::Suppressed,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            EmailStatus::Queued => "QUEUED",
            EmailStatus::Sending => "SENDING",
            EmailStatus::Sent => "SENT",
            EmailStatus::Failed => "FAILED",
            EmailStatus::OutcomeUnknown => "OUTCOME_UNKNOWN",
            EmailStatus::Skipped => "SKIPPED",
            EmailStatus::Suppressed => "SUPPRESSED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.db_value() == value)
    }

    /// HR may send it again (a new row with `resent_from`).
    pub const fn resendable(self) -> bool {
        matches!(self, EmailStatus::Failed | EmailStatus::OutcomeUnknown)
    }
}

/// The wait before attempt `attempts + 1`, when D1 allows another one.
pub fn retry_delay(attempts: i16) -> Option<Duration> {
    if !(1..MAX_ATTEMPTS).contains(&attempts) {
        return None;
    }
    usize::try_from(attempts - 1)
        .ok()
        .and_then(|index| RETRY_DELAYS.get(index).copied())
}

/// `kind_counts` as stored: `{"KIND": n}`, zero counts left out.
pub fn kind_counts_to_db(counts: &[(NotificationKind, u32)]) -> Value {
    let mut map = serde_json::Map::new();
    for (kind, n) in counts {
        if *n > 0 {
            map.insert(kind.db_value().to_owned(), json!(n));
        }
    }
    Value::Object(map)
}

/// The stored `kind_counts`; unknown kinds and bad numbers are left out (never fails a list).
pub fn kind_counts_from_db(value: &Value) -> Vec<(NotificationKind, u32)> {
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    let mut counts: Vec<(NotificationKind, u32)> = map
        .iter()
        .filter_map(|(code, n)| {
            let kind = NotificationKind::from_db(code)?;
            let n = u32::try_from(n.as_u64()?).ok()?;
            (n > 0).then_some((kind, n))
        })
        .collect();
    counts.sort();
    counts
}

/// Queues the delivery job of `outbox_id` in `tx` (now, or at `run_at`).
pub(crate) async fn enqueue_delivery(
    tx: &mut TenantTx,
    outbox_id: Uuid,
    run_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<(), AppError> {
    let mut job = NewJob::new(DELIVER_JOB, json!({ "outbox_id": outbox_id })).retry(Retry::Never);
    if let Some(run_at) = run_at {
        job = job.run_at(run_at);
    }
    jobs::enqueue(tx, job).await.map_err(|_| {
        tracing::error!("email: queueing a delivery failed");
        AppError::internal()
    })?;
    Ok(())
}

/// `alerts.email.collect`'s payload: notices created before `since` are never mailed by the collector
/// (the moment e-mail was switched on), so switching it on does not mail the past.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectPayload {
    pub since: chrono::DateTime<chrono::Utc>,
}

/// Switches the company's collector and digest schedules on or off with `alerts.email.enabled` (called by
/// the settings update in the same transaction). Turning it on again starts from `now`; a schedule that is
/// missing while e-mail is on (a company switched on before slice 3) is created.
pub async fn ensure_setup(
    tx: &mut TenantTx,
    was_enabled: bool,
    enabled: bool,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), AppError> {
    for (name, kind, cron) in SCHEDULES {
        let exists = jobs::schedule_exists(tx, &name).await?;
        if enabled && (!was_enabled || !exists) {
            upsert(tx, name, kind, cron, now, now).await?;
        } else if !enabled && exists {
            jobs::disable_schedule(tx, &name).await?;
        }
    }
    Ok(())
}

/// The two per-company schedules of notice e-mails: (name, job kind, cron).
const SCHEDULES: [(ScheduleName, JobKind, &str); 2] = [
    (COLLECT_SCHEDULE, COLLECT_JOB, COLLECT_CRON),
    (DIGEST_SCHEDULE, DIGEST_JOB, DIGEST_CRON),
];

/// Creates the digest schedule when it is missing, with the collector's `since` (the collector calls it
/// while e-mail is on, so a company switched on before slice 3 gets its digests without a new save).
pub(crate) async fn ensure_digest_schedule(
    tx: &mut TenantTx,
    since: chrono::DateTime<chrono::Utc>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), AppError> {
    if !jobs::schedule_exists(tx, &DIGEST_SCHEDULE).await? {
        upsert(tx, DIGEST_SCHEDULE, DIGEST_JOB, DIGEST_CRON, since, now).await?;
    }
    Ok(())
}

async fn upsert(
    tx: &mut TenantTx,
    name: ScheduleName,
    kind: JobKind,
    cron: &str,
    since: chrono::DateTime<chrono::Utc>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), AppError> {
    let payload =
        serde_json::to_value(CollectPayload { since }).map_err(|_| AppError::internal())?;
    let spec = ScheduleSpec {
        name,
        kind,
        payload,
        cron: CronSchedule::saudi(cron)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

/// Writes one mail to `member` (an outbox row + its notices, once each: UNIQUE per notification) and queues
/// its delivery, all in `tx`. `single` = the one notice a one-notice mail opens (E6). Returns the row id.
pub(crate) async fn queue_mail(
    tx: &mut TenantTx,
    member: Uuid,
    purpose: EmailPurpose,
    items: &[(Uuid, NotificationKind)],
    single: Option<Uuid>,
) -> Result<Uuid, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let mut counts: std::collections::BTreeMap<NotificationKind, u32> =
        std::collections::BTreeMap::new();
    for (_, kind) in items {
        *counts.entry(*kind).or_default() += 1;
    }
    let counts: Vec<(NotificationKind, u32)> = counts.into_iter().collect();
    let ids: Vec<Uuid> = items.iter().map(|(id, _)| *id).collect();
    let outbox_id: Uuid = sqlx::query_scalar(
        "INSERT INTO email_outbox (tenant_id, membership_id, purpose, kind_counts, notification_id, \
           next_attempt_at) VALUES ($1, $2, $3, $4, $5, now()) RETURNING id",
    )
    .bind(tenant)
    .bind(member)
    .bind(purpose.db_value())
    .bind(kind_counts_to_db(&counts))
    .bind(single)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("queue an e-mail"))?;
    sqlx::query(
        "INSERT INTO email_outbox_items (tenant_id, outbox_id, notification_id) \
         SELECT $1, $2, unnest($3::uuid[])",
    )
    .bind(tenant)
    .bind(outbox_id)
    .bind(&ids)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("link notices to their e-mail"))?;
    enqueue_delivery(tx, outbox_id, None).await?;
    Ok(outbox_id)
}

/// The lock both the collector and the digest take, so they never race for the same notices (a notice
/// goes into one mail only: UNIQUE per notification would otherwise fail one of the two runs).
pub(crate) async fn lock_company_mail(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended($1::text || '/alerts.email.collect', 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock email collect"))?;
    Ok(())
}

/// Ends a row with a final state without a connection (SKIPPED / SUPPRESSED / FAILED).
pub(crate) async fn finish(
    tx: &mut TenantTx,
    outbox_id: Uuid,
    status: EmailStatus,
    result: &'static str,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE email_outbox SET status = $3, last_result = $4, sending_since = NULL, next_attempt_at = NULL \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(outbox_id)
    .bind(status.db_value())
    .bind(result)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("finish email outbox row"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d1_waits_one_five_thirty_minutes_two_and_six_hours_then_stops() {
        let waits: Vec<Option<u64>> = (0..=7)
            .map(|attempts| retry_delay(attempts).map(|wait| wait.as_secs()))
            .collect();
        assert_eq!(
            waits,
            [
                None,
                Some(60),
                Some(300),
                Some(1_800),
                Some(7_200),
                Some(21_600),
                None,
                None
            ]
        );
        assert_eq!(MAX_ATTEMPTS, 6);
    }

    #[test]
    fn codes_round_trip_and_only_failed_or_unknown_may_be_resent() {
        for status in EmailStatus::ALL {
            assert_eq!(EmailStatus::from_db(status.db_value()), Some(status));
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                Value::String(status.db_value().to_owned())
            );
        }
        let resendable: Vec<EmailStatus> = EmailStatus::ALL
            .into_iter()
            .filter(|status| status.resendable())
            .collect();
        assert_eq!(
            resendable,
            [EmailStatus::Failed, EmailStatus::OutcomeUnknown]
        );
        for purpose in [
            EmailPurpose::Notice,
            EmailPurpose::Digest,
            EmailPurpose::Test,
        ] {
            assert_eq!(EmailPurpose::from_db(purpose.db_value()), Some(purpose));
        }
    }

    #[test]
    fn kind_counts_hold_codes_and_counts_only() {
        let stored = kind_counts_to_db(&[
            (NotificationKind::LetterReady, 2),
            (NotificationKind::ApprovalWaiting, 10),
            (NotificationKind::TaskOverdue, 0),
        ]);
        assert_eq!(stored, json!({"LETTER_READY": 2, "APPROVAL_WAITING": 10}));
        assert_eq!(
            kind_counts_from_db(&stored),
            [
                (NotificationKind::ApprovalWaiting, 10),
                (NotificationKind::LetterReady, 2)
            ]
        );
        assert!(kind_counts_from_db(&json!({"OTHER": 1, "LETTER_READY": "x"})).is_empty());
        assert!(kind_counts_from_db(&json!([1])).is_empty());
        assert!(CronSchedule::saudi(COLLECT_CRON).is_ok());
        assert!(CronSchedule::saudi(DIGEST_CRON).is_ok());
        for name in [
            DELIVER_JOB.as_str(),
            COLLECT_JOB.as_str(),
            COLLECT_SCHEDULE.as_str(),
            DIGEST_JOB.as_str(),
            DIGEST_SCHEDULE.as_str(),
        ] {
            assert!(jobs::is_valid_name(name), "{name}");
        }
    }
}
