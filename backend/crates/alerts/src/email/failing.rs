//! The in-app notice `EMAIL_DELIVERY_FAILING` (card T-0173 E10): the people who manage the company's
//! e-mail learn that its notice mails are not getting out.
//!
//! - **When.** Asked by the delivery job ([`super::deliver`]) each time a mail (never the test mail)
//!   ends `FAILED`. It looks at the company's state, not at the one mail:
//!   - the server is paused after a refused sign-in (`transport_state` AUTH_FAILED) -> `state`
//!     AUTH_FAILED ("sending is paused");
//!   - otherwise `state` FAILING ("some mails could not be sent") when, among the FAILED mails
//!     created since the company's last SENT mail and within the last [`WINDOW_HOURS`] hours
//!     ([`recent_failures`]):
//!     - at least ONE failed at the server ([`SERVER_FAILURES`]: connection, timeout, TLS, the
//!       server's name or address, or every retry used up on a temporary refusal; q790-3, so a
//!       small company is told after its first lost mail), or
//!     - at least [`FAILED_THRESHOLD`] failed for any reason (a refusal of one recipient counts only
//!       here: one bad address never raises it).
//!
//!     One SENT mail resets the count (q790-1): the server works again. The window is counted on
//!     `created_at` (the outbox has no "ended at" column) and is only an upper bound: it covers the
//!     whole retry chain of [`super::outbox::RETRY_DELAYS`] (about 8.6 hours).
//! - **Who.** Every ACTIVE member holding [`EMAIL_MANAGE`](crate::EMAIL_MANAGE) company-wide (the
//!   grant the settings and the log pages require), whatever his role: the right decides, never a
//!   fixed role. Mandatory: the kind is not one of the company's switchable alert kinds, nor an
//!   e-mail kind a person could mute.
//! - **How often.** At most once per state and Saudi day (Asia/Riyadh) per company, so at most two a
//!   day: the dedupe key is `EMAIL_DELIVERY_FAILING:<company>:<Saudi date>.<state>`, so retries, a
//!   second worker or a second failure the same day add nothing (`UNIQUE (tenant, recipient,
//!   dedupe_key)`), while a pause after a morning of failures is still told (orch decision 2026-12-27).
//! - **No loop.** The kind is not in [`super::EMAIL_KINDS`], so the collector and the digest never
//!   select it: the notice about failing mail is never itself mailed.
//! - **What it holds.** The `state` code only: no address, no count of persons, no server reply.

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::AppError;

use super::digest::company_zone;
use super::outbox::MAX_ATTEMPTS;
use super::settings::{TransportState, transport};
use crate::recipients::Holders;
use crate::{
    EMAIL_MANAGE, EntityType, Notice, NotificationKind, NotificationParams, notify, query_failed,
};

/// FAILED mails (test mails left out) within [`WINDOW_HOURS`] that raise the FAILING notice.
pub const FAILED_THRESHOLD: i64 = 5;

/// The `last_result` codes of a FAILED mail that the server, not one recipient, caused (q790-3); a
/// timeout ends as `CONNECT_FAILED`. A `TEMPORARY_REFUSAL` counts as well, but only once every retry
/// was used up ([`MAX_ATTEMPTS`]): a "not now" to the content is final at once (D1) and is not one.
pub const SERVER_FAILURES: [&str; 5] = [
    "CONNECT_FAILED",
    "TLS_FAILED",
    "PLAINTEXT_NOT_ALLOWED",
    "UNRESOLVABLE",
    "FORBIDDEN_ADDRESS",
];

/// The upper bound of how far back the FAILED mails are counted, on their `created_at`.
pub const WINDOW_HOURS: i32 = 24;

/// The day of the notice is the Saudi calendar day.
const SAUDI_ZONE: &str = "Asia/Riyadh";

/// What the notice says (`params.state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailingState {
    /// Sending is paused: the server refused the sign-in (E10). HR must save the settings again.
    AuthFailed,
    /// Recent mails failed.
    Failing,
}

impl FailingState {
    pub const fn code(self) -> &'static str {
        match self {
            FailingState::AuthFailed => "AUTH_FAILED",
            FailingState::Failing => "FAILING",
        }
    }
}

/// The Saudi date of `now` as `YYYY-MM-DD` (the notice's once-a-day discriminator).
pub fn saudi_day(now: DateTime<Utc>) -> String {
    let zone = company_zone(SAUDI_ZONE);
    jiff::Timestamp::from_second(now.timestamp())
        .map(|at| at.to_zoned(zone).date().to_string())
        // Out of jiff's range (never for a real clock): the UTC date.
        .unwrap_or_else(|_| now.date_naive().to_string())
}

/// The FAILED mails (test mails left out) created since the company's last SENT mail, within the
/// window before `now`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct RecentFailures {
    /// For any reason.
    pub failed: i64,
    /// Of those, at the server ([`SERVER_FAILURES`]).
    pub at_server: i64,
}

/// Counts [`RecentFailures`] of the transaction's company.
pub async fn recent_failures(
    tx: &mut TenantTx,
    now: DateTime<Utc>,
) -> Result<RecentFailures, AppError> {
    sqlx::query_as(
        "SELECT count(*) AS failed, count(*) FILTER (WHERE o.last_result = ANY($4) \
           OR (o.last_result = 'TEMPORARY_REFUSAL' AND o.attempts >= $5)) AS at_server \
         FROM email_outbox AS o \
         WHERE o.tenant_id = $1 AND o.status = 'FAILED' AND o.purpose <> 'TEST' \
           AND o.created_at > $2::timestamptz - make_interval(hours => $3) \
           AND o.created_at > COALESCE((SELECT max(s.sent_at) FROM email_outbox AS s \
                                        WHERE s.tenant_id = $1 AND s.status = 'SENT'), '-infinity')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(now)
    .bind(WINDOW_HOURS)
    .bind(&SERVER_FAILURES[..])
    .bind(MAX_ATTEMPTS)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count failed e-mails"))
}

/// The state to tell, if any: the pause first, else one failure at the server or the threshold.
pub fn state_of(paused: bool, recent: RecentFailures) -> Option<FailingState> {
    if paused {
        Some(FailingState::AuthFailed)
    } else if recent.at_server >= 1 || recent.failed >= FAILED_THRESHOLD {
        Some(FailingState::Failing)
    } else {
        None
    }
}

/// The notice of `state` on `day` for the transaction's company (one per state and day).
pub fn notice_for(tx: &TenantTx, state: FailingState, day: &str) -> Notice {
    Notice::new(
        NotificationKind::EmailDeliveryFailing,
        EntityType::EmailSending,
        *tx.tenant().tenant_id.as_uuid(),
    )
    .with(NotificationParams {
        state: Some(state.code().to_owned()),
        ..NotificationParams::default()
    })
    .once_per(format!("{day}.{}", state.code()))
}

/// After a mail ended `FAILED`: tells the managers of the company's e-mail, once per state and Saudi day, when its
/// sending is paused or failing. Returns the number of new notifications (0 = nothing to tell, or told
/// already today).
pub async fn after_failure(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<u64, AppError> {
    let paused = transport(tx)
        .await?
        .is_some_and(|server| server.transport_state == TransportState::AuthFailed.db_value());
    let recent = if paused {
        RecentFailures::default()
    } else {
        recent_failures(tx, now).await?
    };
    let Some(state) = state_of(paused, recent) else {
        return Ok(0);
    };
    // Who can open the e-mail settings and log: a company-wide grant (`require` = the whole company).
    let recipients = Holders::of(tx, EMAIL_MANAGE).await?.company_wide();
    let notice = notice_for(tx, state, &saudi_day(now));
    let told = notify(tx, &notice, &recipients).await?;
    if told > 0 {
        tracing::info!(
            state = state.code(),
            told,
            "e-mail delivery failing: managers told"
        );
    }
    Ok(told)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::email::email_kind;

    #[test]
    fn the_day_is_the_saudi_day() {
        // 20:59 UTC = 23:59 in Riyadh; 21:00 UTC = the next Saudi day.
        let before = Utc.with_ymd_and_hms(2026, 12, 27, 20, 59, 59).unwrap();
        let after = Utc.with_ymd_and_hms(2026, 12, 27, 21, 0, 0).unwrap();
        assert_eq!(saudi_day(before), "2026-12-27");
        assert_eq!(saudi_day(after), "2026-12-28");
    }

    #[test]
    fn the_pause_comes_first_then_the_threshold() {
        let recent = |failed, at_server| RecentFailures { failed, at_server };
        assert_eq!(state_of(true, recent(0, 0)), Some(FailingState::AuthFailed));
        assert_eq!(
            state_of(true, recent(99, 9)),
            Some(FailingState::AuthFailed)
        );
        assert_eq!(state_of(false, recent(0, 0)), None);
        // Refusals of single recipients: only from the threshold on.
        assert_eq!(state_of(false, recent(FAILED_THRESHOLD - 1, 0)), None);
        assert_eq!(
            state_of(false, recent(FAILED_THRESHOLD, 0)),
            Some(FailingState::Failing)
        );
        // One failure at the server is enough (q790-3).
        assert_eq!(state_of(false, recent(1, 1)), Some(FailingState::Failing));
        assert_eq!(FailingState::AuthFailed.code(), "AUTH_FAILED");
        assert_eq!(FailingState::Failing.code(), "FAILING");
    }

    #[test]
    fn the_notice_is_never_an_email_kind() {
        // The collector and the digest select only e-mail kinds: no mail about failing mail.
        assert_eq!(email_kind(NotificationKind::EmailDeliveryFailing), None);
        assert!(
            !tenancy::settings::EMAIL_KINDS
                .contains(&NotificationKind::EmailDeliveryFailing.db_value())
        );
    }

    #[test]
    fn the_params_hold_the_state_code_only() {
        let params = NotificationParams {
            state: Some(FailingState::AuthFailed.code().to_owned()),
            ..NotificationParams::default()
        };
        assert_eq!(params.check(), Ok(()));
        assert_eq!(
            params.to_db(),
            serde_json::json!({ "state": "AUTH_FAILED" })
        );
        let text = NotificationParams {
            state: Some("Server said: bad password for hr@example.test".to_owned()),
            ..NotificationParams::default()
        };
        assert_eq!(text.check(), Err("state"));
    }
}
