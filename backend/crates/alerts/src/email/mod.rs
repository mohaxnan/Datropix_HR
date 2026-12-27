//! Notice e-mails (card T-0173). Slice 1: the company's mail settings and its own SMTP server
//! ([`settings`]), each person's choices ([`preferences`]), the outbound address rule E9 ([`address`]),
//! the closed mail texts ([`render`]), the SMTP client in steps ([`smtp`]) and the test mail
//! ([`test_mail`]). Slice 2: the outbox and its states ([`outbox`]), the per-minute collector that
//! groups new notices into one mail per person ([`collect`]), the sending job ([`deliver`]) and the log
//! for HR ([`log`]). Slice 3: the daily and weekly digest of DAILY / WEEKLY members ([`digest`]).
//! E10 follow-up: the in-app notice `EMAIL_DELIVERY_FAILING` to the managers of the company's e-mail
//! when sending is paused or failing ([`failing`]); it is never mailed itself.
//!
//! Rules kept everywhere:
//! - E1: a mail holds only the company display name, fixed labels per notice kind, a count, a link
//!   made of ids, and fixed help text. The renderer takes nothing else, so nothing private can reach it.
//! - E8: the SMTP password is a tenant secret ([`SMTP_PASSWORD_SECRET`]); it is never returned,
//!   logged, audited or put in a job payload.
//! - E9: the worker connects only to the saved host, on [`address::ALLOWED_PORTS`], and only when the
//!   name resolves to public addresses — checked on save AND again at every connect.
//! - Only the worker reads a member's address (door `alerts_member_email`, EXECUTE for `app_worker`).

pub mod address;
pub mod collect;
pub mod deliver;
pub mod digest;
pub mod failing;
pub mod log;
pub mod outbox;
pub mod preferences;
pub mod render;
pub mod settings;
pub mod smtp;
pub mod test_mail;

use serde::{Deserialize, Serialize};

use crate::NotificationKind;

/// Name of the company's SMTP password in the tenant secret store.
pub const SMTP_PASSWORD_SECRET: &str = "alerts.smtp.password";

/// The notification kinds that can go by e-mail, and whether the person may mute them (E3). The
/// approver's own queue (`APPROVAL_WAITING`, `APPROVAL_REMINDER`) cannot be muted while the company
/// sends it. Equal to `tenancy::settings::EMAIL_KINDS` (test below).
pub const EMAIL_KINDS: [(NotificationKind, bool); 9] = [
    (NotificationKind::ApprovalWaiting, true),
    (NotificationKind::ApprovalReminder, true),
    (NotificationKind::RequestApproved, false),
    (NotificationKind::RequestRejected, false),
    (NotificationKind::LetterReady, false),
    (NotificationKind::PayslipAvailable, false),
    (NotificationKind::TaskDueToday, false),
    (NotificationKind::TaskOverdue, false),
    (NotificationKind::DocumentExpiring, false),
];

/// `Some(mandatory)` when `kind` can go by e-mail.
pub fn email_kind(kind: NotificationKind) -> Option<bool> {
    EMAIL_KINDS
        .iter()
        .find(|(one, _)| *one == kind)
        .map(|(_, mandatory)| *mandatory)
}

/// The language of a mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MailLanguage {
    Ar,
    En,
}

impl MailLanguage {
    pub const fn db_value(self) -> &'static str {
        match self {
            MailLanguage::Ar => "AR",
            MailLanguage::En => "EN",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "AR" => Some(MailLanguage::Ar),
            "EN" => Some(MailLanguage::En),
            _ => None,
        }
    }

    /// From the company's `general.default_language` (`ar` / `en`); anything else is Arabic.
    pub fn from_company_default(value: &str) -> Self {
        if value == "en" {
            MailLanguage::En
        } else {
            MailLanguage::Ar
        }
    }

    /// The `Content-Language` / `lang` value.
    pub const fn tag(self) -> &'static str {
        match self {
            MailLanguage::Ar => "ar",
            MailLanguage::En => "en",
        }
    }
}

/// What the deployment allows on top of E9 (process configuration, never a company setting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MailPolicy {
    /// `MAIL_ALLOW_PLAINTEXT=true` (local demo with the Mailpit catcher only; refused in staging and
    /// production at start-up): a server without TLS is used in clear text, and a loopback or private
    /// address is accepted. Link-local and cloud metadata addresses stay refused.
    pub allow_local_catcher: bool,
}

/// The variable both the api and the worker read into [`MailPolicy`].
pub const ALLOW_PLAINTEXT_VAR: &str = "MAIL_ALLOW_PLAINTEXT";

impl MailPolicy {
    /// From `MAIL_ALLOW_PLAINTEXT` (unset / empty / `false` = strict). `true` only when the process
    /// runs as `local` or `test`; elsewhere the process must refuse to start (the error text).
    pub fn from_setting(value: Option<&str>, local_or_test: bool) -> Result<Self, &'static str> {
        match value.map(str::trim).unwrap_or_default() {
            "" | "false" => Ok(MailPolicy::default()),
            "true" if local_or_test => Ok(MailPolicy {
                allow_local_catcher: true,
            }),
            "true" => {
                Err("true is allowed only with APP_ENV=local or test (the demo mail catcher)")
            }
            _ => Err("must be true or false"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_email_kinds_are_the_ones_tenancy_accepts() {
        let codes: Vec<&str> = EMAIL_KINDS
            .iter()
            .map(|(kind, _)| kind.db_value())
            .collect();
        assert_eq!(codes, tenancy::settings::EMAIL_KINDS.to_vec());
        assert_eq!(email_kind(NotificationKind::ApprovalWaiting), Some(true));
        assert_eq!(email_kind(NotificationKind::LetterReady), Some(false));
        assert_eq!(email_kind(NotificationKind::BankAccountChanged), None);
    }

    #[test]
    fn the_plaintext_switch_is_for_local_work_only() {
        assert_eq!(
            MailPolicy::from_setting(None, false),
            Ok(MailPolicy::default())
        );
        assert_eq!(
            MailPolicy::from_setting(Some("false"), false),
            Ok(MailPolicy::default())
        );
        assert!(
            MailPolicy::from_setting(Some("true"), true)
                .unwrap()
                .allow_local_catcher
        );
        assert!(MailPolicy::from_setting(Some("true"), false).is_err());
        assert!(MailPolicy::from_setting(Some("yes"), true).is_err());
    }

    #[test]
    fn languages_round_trip() {
        for language in [MailLanguage::Ar, MailLanguage::En] {
            assert_eq!(MailLanguage::from_db(language.db_value()), Some(language));
        }
        assert_eq!(MailLanguage::from_company_default("en"), MailLanguage::En);
        assert_eq!(MailLanguage::from_company_default("ar"), MailLanguage::Ar);
    }
}
