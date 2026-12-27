//! The in-app notice `EMAIL_DELIVERY_FAILING` (card T-0173 E10): the people who manage the company's
//! e-mail learn that its notice mails are not getting out.
//!
//! - **When.** Asked by the delivery job ([`super::deliver`]) each time a mail (never the test mail)
//!   ends `FAILED`. It looks at the company's state, not at the one mail:
//!   - the server is paused after a refused sign-in (`transport_state` AUTH_FAILED) -> `state`
//!     AUTH_FAILED ("sending is paused");
//!   - otherwise, at least [`FAILED_THRESHOLD`] mails created in the last [`WINDOW_HOURS`] hours ended
//!     `FAILED` -> `state` FAILING ("some mails could not be sent"). The window is counted on
//!     `created_at` (the outbox has no "ended at" column): it covers the whole retry chain of
//!     [`super::outbox::RETRY_DELAYS`] (about 8.6 hours), so a mail that failed after its last wait
//!     still counts, and a single bad address does not raise it.
//! - **Who.** Every ACTIVE member holding [`EMAIL_MANAGE`](crate::EMAIL_MANAGE) company-wide (the
//!   grant the settings and the log pages require), whatever his role: the right decides, never a
//!   fixed role. Mandatory: the kind is not one of the company's switchable alert kinds, nor an
//!   e-mail kind a person could mute.
//! - **How often.** At most once per Saudi day (Asia/Riyadh) per company: the dedupe key is
//!   `EMAIL_DELIVERY_FAILING:<company>:<Saudi date>`, so retries, a second worker or a second failure
//!   the same day add nothing (`UNIQUE (tenant, recipient, dedupe_key)`). The first state of the day is
//!   the one told.
//! - **No loop.** The kind is not in [`super::EMAIL_KINDS`], so the collector and the digest never
//!   select it: the notice about failing mail is never itself mailed.
//! - **What it holds.** The `state` code only: no address, no count of persons, no server reply.

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::AppError;

use super::digest::company_zone;
use super::settings::{TransportState, transport};
use crate::recipients::Holders;
use crate::{
    EMAIL_MANAGE, EntityType, Notice, NotificationKind, NotificationParams, notify, query_failed,
};

/// FAILED mails (test mails left out) within [`WINDOW_HOURS`] that raise the FAILING notice.
pub const FAILED_THRESHOLD: i64 = 5;

/// How far back the FAILED mails are counted, on their `created_at`.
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

/// The state to tell, if any: the pause first, else the threshold.
pub fn state_of(paused: bool, failed_recently: i64) -> Option<FailingState> {
    if paused {
        Some(FailingState::AuthFailed)
    } else if failed_recently >= FAILED_THRESHOLD {
        Some(FailingState::Failing)
    } else {
        None
    }
}

/// The notice of `day` for the transaction's company.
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
    .once_per(day)
}

/// After a mail ended `FAILED`: tells the managers of the company's e-mail, once a Saudi day, when its
/// sending is paused or failing. Returns the number of new notifications (0 = nothing to tell, or told
/// already today).
pub async fn after_failure(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<u64, AppError> {
    let paused = transport(tx)
        .await?
        .is_some_and(|server| server.transport_state == TransportState::AuthFailed.db_value());
    let failed_recently: i64 = if paused {
        0
    } else {
        sqlx::query_scalar(
            "SELECT count(*) FROM email_outbox \
             WHERE tenant_id = $1 AND status = 'FAILED' AND purpose <> 'TEST' \
               AND created_at > $2::timestamptz - make_interval(hours => $3)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(now)
        .bind(WINDOW_HOURS)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("count failed e-mails"))?
    };
    let Some(state) = state_of(paused, failed_recently) else {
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
        assert_eq!(state_of(true, 0), Some(FailingState::AuthFailed));
        assert_eq!(state_of(true, 99), Some(FailingState::AuthFailed));
        assert_eq!(state_of(false, FAILED_THRESHOLD - 1), None);
        assert_eq!(
            state_of(false, FAILED_THRESHOLD),
            Some(FailingState::Failing)
        );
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
