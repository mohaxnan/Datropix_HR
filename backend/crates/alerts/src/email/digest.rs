//! The daily and weekly digest (card T-0173 S3, E5): a DAILY or WEEKLY member gets ONE mail per period
//! with the count per kind of the notices he did not get by mail yet, at the company's digest hour
//! (`alerts.email.digest_hour`; the weekly one on `alerts.email.weekly_day`) in the company's time zone
//! (`general.timezone`).
//!
//! How a period works:
//! - The digest time of a period is the last `digest_hour`:00 (on the weekly day for WEEKLY) at or before
//!   the run, read in the company's zone ([`latest_instant`]). The schedule beats every quarter hour, so a
//!   run that was missed (worker down) is made up by the next one, and a change of the hour or the day
//!   needs no new schedule.
//! - A period's mail holds the notices created BEFORE its digest time and not mailed yet (UNIQUE per
//!   notification in `email_outbox_items`: none is mailed twice, none is lost when the mode changes).
//!   Notices from the period before are taken too (a notice that missed a digest because it was committed
//!   just as it was built, or because the worker was down a whole period); older ones stay in-app only.
//! - One digest per member and period: a member who already has a DIGEST row created at or after the
//!   period's digest time gets nothing more in it (a resend by HR does not count). An empty period
//!   writes no row and sends no mail.
//! - The choices are read when the mail is built: the mode (only DAILY / WEEKLY members), the muted
//!   kinds and the company's kinds. Mandatory kinds are mailed at once by the collector; one still
//!   waiting goes in the digest.
//!
//! The mail goes through the same outbox and delivery job as every other mail (purpose `DIGEST`): the
//! same E2 / E10 / D1 rules, `OUTCOME_UNKNOWN` never sent again by the system. The collector and the
//! digest take the same per-company lock.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use db::TenantTx;
use jiff::tz::{Offset, TimeZone};
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler};
use kernel::AppError;
use uuid::Uuid;

use super::collect::choices_of;
use super::outbox::{CollectPayload, EmailPurpose, lock_company_mail, queue_mail};
use super::preferences::EmailMode;
use super::settings::{EmailTransportKind, TransportState, company_keys, transport};
use super::{EMAIL_KINDS, email_kind};
use crate::{NotificationKind, query_failed};

/// The zone used when the company's `general.timezone` is not a known IANA id.
const DEFAULT_ZONE: &str = "Asia/Riyadh";
/// The defaults of `alerts.email.digest_hour` / `alerts.email.weekly_day` (used for a stored value out of
/// range, which the settings checks never let in).
const DEFAULT_HOUR: i8 = 7;
const DEFAULT_WEEKLY_DAY: i8 = 0;

/// The company's zone (an IANA id resolved with the bundled tz database); Asia/Riyadh (UTC+3 all year)
/// when unknown.
pub fn company_zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap_or_else(|_| {
        TimeZone::get(DEFAULT_ZONE).unwrap_or_else(|_| TimeZone::fixed(Offset::constant(3)))
    })
}

/// The last digest time at or before `now`: `hour`:00 in `zone`, on a day whose weekday is `weekday`
/// (0 = Sunday … 6 = Saturday) when given, else on any day. A local hour that does not exist that day
/// (a daylight-saving gap) is read as the hour after it.
pub fn latest_instant(
    now: DateTime<Utc>,
    zone: &TimeZone,
    hour: i8,
    weekday: Option<i8>,
) -> Option<DateTime<Utc>> {
    let mut day = jiff::Timestamp::from_second(now.timestamp())
        .ok()?
        .to_zoned(zone.clone())
        .date();
    // Today and the eight days before it always hold a matching day at or before `now`.
    for _ in 0..9 {
        if weekday.is_none_or(|wanted| day.weekday().to_sunday_zero_offset() == wanted) {
            let at = day.at(hour, 0, 0, 0).to_zoned(zone.clone()).ok()?;
            let at = DateTime::from_timestamp(at.timestamp().as_second(), 0)?;
            if at <= now {
                return Some(at);
            }
        }
        day = day.yesterday().ok()?;
    }
    None
}

/// The notices one digest run may take for a mode: created in `[start, end)`. `end` is the period's
/// digest time; `start` is the digest time two periods back (stragglers of the period before).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigestWindow {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// The windows of the DAILY and the WEEKLY digest at `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigestWindows {
    pub daily: DigestWindow,
    pub weekly: DigestWindow,
}

impl DigestWindows {
    /// From the company's settings; an hour or day out of range is read as its default.
    pub fn at(
        now: DateTime<Utc>,
        zone: &TimeZone,
        digest_hour: i32,
        weekly_day: i32,
    ) -> Option<Self> {
        let hour = i8::try_from(digest_hour)
            .ok()
            .filter(|hour| (0..=23).contains(hour))
            .unwrap_or(DEFAULT_HOUR);
        let day = i8::try_from(weekly_day)
            .ok()
            .filter(|day| (0..=6).contains(day))
            .unwrap_or(DEFAULT_WEEKLY_DAY);
        Some(DigestWindows {
            daily: window(now, zone, hour, None)?,
            weekly: window(now, zone, hour, Some(day))?,
        })
    }
}

fn window(
    now: DateTime<Utc>,
    zone: &TimeZone,
    hour: i8,
    weekday: Option<i8>,
) -> Option<DigestWindow> {
    let before = |at: DateTime<Utc>| latest_instant(at - Duration::seconds(1), zone, hour, weekday);
    let end = latest_instant(now, zone, hour, weekday)?;
    let start = before(before(end)?)?;
    Some(DigestWindow { start, end })
}

/// Whether `kind` goes in the digest of a member who muted `muted` (E3: a mandatory kind cannot be
/// muted; a kind that never goes by e-mail never does).
pub fn in_digest(muted: &[NotificationKind], kind: NotificationKind) -> bool {
    email_kind(kind).is_some_and(|mandatory| mandatory || !muted.contains(&kind))
}

/// What one run did (for tests and the log line).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Digested {
    /// Digest mails queued.
    pub mails: u32,
    /// Notices put into them.
    pub notices: u32,
}

/// One run for the transaction's company at `now`. Notices created before `since` (the moment e-mail
/// was switched on) are left out.
pub async fn digest_once(
    tx: &mut TenantTx,
    since: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<Digested, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    lock_company_mail(tx).await?;
    let mut done = Digested::default();
    let keys = company_keys(tx).await?;
    if !keys.enabled || keys.transport != EmailTransportKind::Company {
        return Ok(done);
    }
    // A paused company (refused sign-in, E10) builds nothing; the notices wait in the window.
    match transport(tx).await? {
        Some(server) if server.transport_state != TransportState::AuthFailed.db_value() => {}
        _ => return Ok(done),
    }
    let kinds: Vec<String> = EMAIL_KINDS
        .iter()
        .filter(|(kind, _)| keys.kinds.contains(kind))
        .map(|(kind, _)| kind.db_value().to_owned())
        .collect();
    if kinds.is_empty() {
        return Ok(done);
    }
    let company = tenancy::settings::current_settings(tx).await?;
    let zone = company_zone(&company.timezone);
    let Some(windows) = DigestWindows::at(now, &zone, keys.digest_hour, keys.weekly_day) else {
        tracing::error!("email digest: no digest time could be computed");
        return Ok(done);
    };

    let notices: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT n.id, n.recipient_membership_id, n.kind \
         FROM email_preferences AS p \
         CROSS JOIN LATERAL (SELECT \
             CASE p.mode WHEN 'WEEKLY' THEN $5::timestamptz ELSE $3::timestamptz END AS w_start, \
             CASE p.mode WHEN 'WEEKLY' THEN $6::timestamptz ELSE $4::timestamptz END AS w_end) AS w \
         JOIN notifications AS n \
           ON n.tenant_id = p.tenant_id AND n.recipient_membership_id = p.membership_id \
         WHERE p.tenant_id = $1 AND p.mode IN ('DAILY', 'WEEKLY') AND n.kind = ANY($2) AND NOT n.in_app_only \
           AND n.created_at >= $7 AND n.created_at >= w.w_start AND n.created_at < w.w_end \
           AND NOT EXISTS (SELECT 1 FROM email_outbox_items AS i \
                           WHERE i.tenant_id = n.tenant_id AND i.notification_id = n.id) \
           AND NOT EXISTS (SELECT 1 FROM email_outbox AS o \
                           WHERE o.tenant_id = p.tenant_id AND o.membership_id = p.membership_id \
                             AND o.purpose = 'DIGEST' AND o.resent_from IS NULL AND o.created_at >= w.w_end) \
         ORDER BY n.created_at, n.id",
    )
    .bind(tenant)
    .bind(&kinds)
    .bind(windows.daily.start)
    .bind(windows.daily.end)
    .bind(windows.weekly.start)
    .bind(windows.weekly.end)
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read notices for the digest"))?;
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
    let mut mails: BTreeMap<Uuid, Vec<(Uuid, NotificationKind)>> = BTreeMap::new();
    for (notification_id, member, kind) in notices {
        let Some(kind) = NotificationKind::from_db(&kind) else {
            continue;
        };
        let Some((mode, muted)) = choices.get(&member) else {
            continue;
        };
        if matches!(mode, EmailMode::Daily | EmailMode::Weekly) && in_digest(muted, kind) {
            mails
                .entry(member)
                .or_default()
                .push((notification_id, kind));
        }
    }
    for (member, items) in mails {
        queue_mail(tx, member, EmailPurpose::Digest, &items, None).await?;
        done.mails += 1;
        done.notices += u32::try_from(items.len()).unwrap_or(u32::MAX);
    }
    Ok(done)
}

/// The worker side of [`super::outbox::DIGEST_JOB`] (idempotent: one digest per member and period).
#[derive(Debug, Clone, Copy, Default)]
pub struct DigestHandler;

impl JobHandler for DigestHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let payload: CollectPayload = job.payload_as()?;
            let mut tx = job.begin().await?;
            let done = digest_once(&mut tx, payload.since, Utc::now())
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "email digest failed");
                    JobFailure::retry("email digest failed")
                })?;
            tx.commit().await?;
            if done != Digested::default() {
                tracing::info!(mails = done.mails, notices = done.notices, "email digest");
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;

    use super::*;

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).single().unwrap()
    }

    fn riyadh() -> TimeZone {
        company_zone("Asia/Riyadh")
    }

    #[test]
    fn the_daily_time_is_the_company_hour_in_its_zone() {
        // 07:00 in Riyadh = 04:00 UTC.
        let zone = riyadh();
        assert_eq!(
            latest_instant(utc(2026, 12, 27, 4, 0), &zone, 7, None),
            Some(utc(2026, 12, 27, 4, 0))
        );
        assert_eq!(
            latest_instant(utc(2026, 12, 27, 3, 59), &zone, 7, None),
            Some(utc(2026, 12, 26, 4, 0))
        );
        assert_eq!(
            latest_instant(utc(2026, 12, 27, 20, 0), &zone, 7, None),
            Some(utc(2026, 12, 27, 4, 0))
        );
        // Midnight in Riyadh is 21:00 UTC the day before.
        assert_eq!(
            latest_instant(utc(2026, 12, 27, 1, 0), &zone, 0, None),
            Some(utc(2026, 12, 26, 21, 0))
        );
    }

    #[test]
    fn the_weekly_time_is_on_the_chosen_day() {
        let zone = riyadh();
        // 2026-12-27 is a Sunday (0); 2026-12-30 a Wednesday (3).
        let sunday_seven = utc(2026, 12, 27, 4, 0);
        assert_eq!(
            latest_instant(utc(2027, 1, 2, 12, 0), &zone, 7, Some(0)),
            Some(sunday_seven)
        );
        assert_eq!(
            latest_instant(sunday_seven, &zone, 7, Some(0)),
            Some(sunday_seven)
        );
        assert_eq!(
            latest_instant(sunday_seven - Duration::seconds(1), &zone, 7, Some(0)),
            Some(utc(2026, 12, 20, 4, 0))
        );
        assert_eq!(
            latest_instant(utc(2027, 1, 2, 12, 0), &zone, 7, Some(3)),
            Some(utc(2026, 12, 30, 4, 0))
        );
        // Every weekday and hour finds a time within the last week.
        let now = utc(2027, 3, 3, 10, 30);
        for day in 0..=6 {
            for hour in 0..=23 {
                let at = latest_instant(now, &zone, hour, Some(day)).unwrap();
                assert!(at <= now && now - at < Duration::days(7), "{day} {hour}");
            }
        }
    }

    #[test]
    fn another_zone_moves_the_time_and_an_unknown_zone_is_riyadh() {
        // 07:00 in London in winter = 07:00 UTC; in summer (BST) = 06:00 UTC.
        let london = company_zone("Europe/London");
        assert_eq!(
            latest_instant(utc(2027, 1, 10, 12, 0), &london, 7, None),
            Some(utc(2027, 1, 10, 7, 0))
        );
        assert_eq!(
            latest_instant(utc(2027, 7, 10, 12, 0), &london, 7, None),
            Some(utc(2027, 7, 10, 6, 0))
        );
        let unknown = company_zone("Mars/Olympus_Mons");
        assert_eq!(
            latest_instant(utc(2026, 12, 27, 12, 0), &unknown, 7, None),
            Some(utc(2026, 12, 27, 4, 0))
        );
    }

    #[test]
    fn a_window_ends_at_the_digest_time_and_reaches_two_periods_back() {
        let zone = riyadh();
        let windows = DigestWindows::at(utc(2026, 12, 30, 10, 0), &zone, 7, 0).unwrap();
        assert_eq!(
            windows.daily,
            DigestWindow {
                start: utc(2026, 12, 28, 4, 0),
                end: utc(2026, 12, 30, 4, 0),
            }
        );
        assert_eq!(
            windows.weekly,
            DigestWindow {
                start: utc(2026, 12, 13, 4, 0),
                end: utc(2026, 12, 27, 4, 0),
            }
        );
        // Out-of-range stored values read as the defaults (07:00, Sunday).
        assert_eq!(
            DigestWindows::at(utc(2026, 12, 30, 10, 0), &zone, 99, -1),
            Some(windows)
        );
    }

    #[test]
    fn the_digest_takes_what_the_person_did_not_mute() {
        let letter = NotificationKind::LetterReady;
        let approval = NotificationKind::ApprovalWaiting;
        assert!(in_digest(&[], letter));
        assert!(!in_digest(&[letter], letter));
        // Mandatory: never muted.
        assert!(in_digest(&[approval], approval));
        // Not an e-mail kind.
        assert!(!in_digest(&[], NotificationKind::BankAccountChanged));
    }
}
