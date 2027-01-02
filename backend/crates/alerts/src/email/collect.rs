//! The collector (card T-0173 S2, E5): every minute, per company, the new notices of the e-mail kinds
//! become ONE mail per person ("3 approvals wait for you"), written as an outbox row + its items in one
//! transaction, with the delivery job queued in the same transaction (E7: the producer of a notice never
//! waits for mail; the collector reads `notifications` afterwards).
//!
//! Who gets what (E3): INSTANT members get every kind the company sends, and every notice somebody asked a mail for
//! (`mail_asked`, T-0236), that they did not mute; OFF
//! members get only the mandatory kinds; DAILY / WEEKLY members get the mandatory kinds now (an approver's
//! queue never waits for a digest) and the rest in their digest ([`super::digest`]), so those notices are
//! left alone here. Idempotent by `email_outbox_items` (UNIQUE per notification): a re-run,
//! or a restart after a crash, never mails a notice twice.
//!
//! Each run also sweeps the company's unfinished rows: a `SENDING` row whose worker stopped mid-send is
//! `OUTCOME_UNKNOWN` (it may have been delivered: never sent again by the system, E10), and a `QUEUED`
//! row whose job was lost gets a new job (a duplicate job does nothing: a row is claimed once).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler};
use kernel::AppError;
use uuid::Uuid;

use super::outbox::{
    CollectPayload, EmailPurpose, OVERDUE_QUEUED_MINUTES, STALE_SENDING_MINUTES, enqueue_delivery,
    ensure_digest_schedule, lock_company_mail, queue_mail,
};
use super::preferences::EmailMode;
use super::settings::{EmailTransportKind, TransportState, company_keys, transport};
use super::{EMAIL_KINDS, email_kind};
use crate::{NotificationKind, query_failed};

/// Notices older than this are never mailed instantly (a company paused for days does not flood its
/// people when it resumes; the in-app notice is there).
pub const INSTANT_WINDOW_HOURS: i32 = 24;

/// At most this many notices per run; the rest follow a minute later.
pub const NOTICES_PER_RUN: i64 = 5_000;

/// What one run did (for tests and the log line).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Collected {
    /// New mails queued.
    pub mails: u32,
    /// Notices put into them.
    pub notices: u32,
    /// `SENDING` rows ended as `OUTCOME_UNKNOWN`.
    pub stale: u32,
    /// `QUEUED` rows that got a new job.
    pub requeued: u32,
}

/// What the person's mode lets through for `kind` (E3). Mandatory kinds cannot be muted.
pub fn mailed_now(mode: EmailMode, muted: &[NotificationKind], kind: NotificationKind) -> bool {
    let Some(mandatory) = email_kind(kind) else {
        return false;
    };
    match mode {
        EmailMode::Instant => mandatory || !muted.contains(&kind),
        // The optional kinds of a digest member wait for the digest (slice 3).
        EmailMode::Off | EmailMode::Daily | EmailMode::Weekly => mandatory,
    }
}

/// One run for the transaction's company. Notices created before `since` are left out.
pub async fn collect_once(tx: &mut TenantTx, since: DateTime<Utc>) -> Result<Collected, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // One run at a time per company, and never beside a digest run (both would race for the same notices).
    lock_company_mail(tx).await?;
    let mut done = Collected::default();
    let keys = company_keys(tx).await?;
    if !keys.enabled || keys.transport != EmailTransportKind::Company {
        return Ok(done);
    }
    ensure_digest_schedule(tx, since, Utc::now()).await?;
    let Some(server) = transport(tx).await? else {
        return Ok(done);
    };

    done.stale = u32::try_from(
        sqlx::query(
            "UPDATE email_outbox SET status = 'OUTCOME_UNKNOWN', last_result = 'WORKER_STOPPED', \
               sending_since = NULL, next_attempt_at = NULL \
             WHERE tenant_id = $1 AND status = 'SENDING' AND sending_since < now() - make_interval(mins => $2)",
        )
        .bind(tenant)
        .bind(STALE_SENDING_MINUTES)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("end stale email sends"))?
        .rows_affected(),
    )
    .unwrap_or(u32::MAX);

    // E10: a refused sign-in pauses the company's sending until HR saves the server again.
    if server.transport_state == TransportState::AuthFailed.db_value() {
        return Ok(done);
    }

    let lost: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE email_outbox SET next_attempt_at = now() \
         WHERE tenant_id = $1 AND status = 'QUEUED' AND next_attempt_at < now() - make_interval(mins => $2) \
         RETURNING id",
    )
    .bind(tenant)
    .bind(OVERDUE_QUEUED_MINUTES)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find lost email deliveries"))?;
    for outbox_id in &lost {
        enqueue_delivery(tx, *outbox_id, None).await?;
    }
    done.requeued = u32::try_from(lost.len()).unwrap_or(u32::MAX);

    let kinds: Vec<String> = EMAIL_KINDS
        .iter()
        .filter(|(kind, _)| keys.kinds.contains(kind))
        .map(|(kind, _)| kind.db_value().to_owned())
        .collect();
    let mandatory: Vec<String> = EMAIL_KINDS
        .iter()
        .filter(|(kind, mandatory)| *mandatory && keys.kinds.contains(kind))
        .map(|(kind, _)| kind.db_value().to_owned())
        .collect();
    // q752-1: only the notices that go NOW are read (the rule of [`mailed_now`], in SQL), so the run limit
    // counts mail-bound notices only. Each of them is linked to its mail in this transaction and never read
    // again; notices left for the digest, the optional kinds of an OFF member and muted kinds are never
    // selected, so however many of them there are, a new INSTANT notice still goes out. A member whose
    // choice changes back to INSTANT gets his waiting notices at the next run (within the window).
    let notices: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT n.id, n.recipient_membership_id, n.kind FROM notifications AS n \
         LEFT JOIN email_preferences AS p \
           ON p.tenant_id = n.tenant_id AND p.membership_id = n.recipient_membership_id \
         WHERE n.tenant_id = $1 AND (n.kind = ANY($2) OR n.mail_asked) AND NOT n.in_app_only AND n.created_at >= $3 \
           AND n.created_at > now() - make_interval(hours => $4) \
           AND (n.kind = ANY($6) OR (COALESCE(p.mode, 'INSTANT') = 'INSTANT' \
                AND NOT (n.kind = ANY(COALESCE(p.muted_kinds, '{}'::text[]))))) \
           AND NOT EXISTS (SELECT 1 FROM email_outbox_items AS i \
                           WHERE i.tenant_id = n.tenant_id AND i.notification_id = n.id) \
         ORDER BY n.created_at, n.id LIMIT $5",
    )
    .bind(tenant)
    .bind(&kinds)
    .bind(since)
    .bind(INSTANT_WINDOW_HOURS)
    .bind(NOTICES_PER_RUN)
    .bind(&mandatory)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read new notices for e-mail"))?;
    if notices.is_empty() {
        return Ok(done);
    }

    let members: Vec<Uuid> = notices
        .iter()
        .map(|(_, member, _)| *member)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let choices = choices_of(tx, &members).await?;
    // Per member: the notices that go now, in creation order.
    let mut mails: BTreeMap<Uuid, Vec<(Uuid, NotificationKind)>> = BTreeMap::new();
    for (notification_id, member, kind) in notices {
        let Some(kind) = NotificationKind::from_db(&kind) else {
            continue;
        };
        let (mode, muted) = choices
            .get(&member)
            .map_or((EmailMode::Instant, &[][..]), |(mode, muted)| {
                (*mode, muted.as_slice())
            });
        if mailed_now(mode, muted, kind) {
            mails
                .entry(member)
                .or_default()
                .push((notification_id, kind));
        }
    }

    for (member, items) in mails {
        let single = (items.len() == 1).then(|| items[0].0);
        queue_mail(tx, member, EmailPurpose::Notice, &items, single).await?;
        done.mails += 1;
        done.notices += u32::try_from(items.len()).unwrap_or(u32::MAX);
    }
    Ok(done)
}

/// Mode and muted kinds of these members (no row = INSTANT, nothing muted).
pub(crate) async fn choices_of(
    tx: &mut TenantTx,
    members: &[Uuid],
) -> Result<BTreeMap<Uuid, (EmailMode, Vec<NotificationKind>)>, AppError> {
    let rows: Vec<(Uuid, String, Vec<String>)> = sqlx::query_as(
        "SELECT membership_id, mode, muted_kinds FROM email_preferences \
         WHERE tenant_id = $1 AND membership_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(members)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read e-mail choices"))?;
    Ok(rows
        .into_iter()
        .map(|(member, mode, muted)| {
            let mode = EmailMode::from_db(&mode).unwrap_or(EmailMode::Instant);
            let muted = muted
                .iter()
                .filter_map(|code| NotificationKind::from_db(code))
                .collect();
            (member, (mode, muted))
        })
        .collect())
}

/// The worker side of [`super::outbox::COLLECT_JOB`] (idempotent: retried by the queue).
#[derive(Debug, Clone, Copy, Default)]
pub struct CollectHandler;

impl JobHandler for CollectHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let payload: CollectPayload = job.payload_as()?;
            let mut tx = job.begin().await?;
            let done = collect_once(&mut tx, payload.since)
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "email collect failed");
                    JobFailure::retry("email collect failed")
                })?;
            tx.commit().await?;
            if done != Collected::default() {
                tracing::info!(
                    mails = done.mails,
                    notices = done.notices,
                    stale = done.stale,
                    requeued = done.requeued,
                    "email collect"
                );
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_decides_what_goes_now() {
        let approval = NotificationKind::ApprovalWaiting;
        let letter = NotificationKind::LetterReady;
        let other = NotificationKind::BankAccountChanged;
        assert!(mailed_now(EmailMode::Instant, &[], letter));
        assert!(!mailed_now(EmailMode::Instant, &[letter], letter));
        // A mandatory kind goes even when it is in the muted list and when the person chose OFF (E3).
        assert!(mailed_now(EmailMode::Instant, &[approval], approval));
        assert!(mailed_now(EmailMode::Off, &[], approval));
        assert!(!mailed_now(EmailMode::Off, &[], letter));
        // Digest members: the mandatory kinds now, the rest in the digest.
        assert!(mailed_now(EmailMode::Daily, &[], approval));
        assert!(mailed_now(EmailMode::Weekly, &[approval], approval));
        assert!(!mailed_now(EmailMode::Daily, &[], letter));
        assert!(!mailed_now(EmailMode::Weekly, &[], letter));
        // A kind that never goes by e-mail.
        assert!(!mailed_now(EmailMode::Instant, &[], other));
    }
}
