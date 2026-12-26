//! Sending one mail through an SMTP server, step by step, so the outcome is known exactly (card
//! T-0173 E10, orch decision D1 on ADR-0010):
//! - [`SendOutcome::Accepted`]: the server answered 2xx after the message content;
//! - [`SendOutcome::Refused`]: the server (or the network) refused BEFORE the content was sent —
//!   the message was not accepted, so it may be tried again ([`SendOutcome::may_retry`]) unless the
//!   reply was permanent (5xx) — or the server answered the content with a refusal (definite, never
//!   retried by itself);
//! - [`SendOutcome::OutcomeUnknown`]: the connection broke after the content was sent and before
//!   the reply. It may have been delivered: NEVER retried automatically.
//!
//! [`MailTransport`] is the port; [`LettreTransport`] the real client (lettre, rustls + ring +
//! webpki roots, certificates always checked). Tests use a recording fake. Nothing here logs an
//! address, a subject or a server reply text.

use std::net::SocketAddr;
use std::time::Duration;

use jobs::BoxFuture;
use lettre::message::header::{HeaderName, HeaderValue};
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{AsyncSmtpConnection, TlsParameters};
use lettre::transport::smtp::commands::{Data, Mail, Rcpt};
use lettre::transport::smtp::extension::{ClientId, Extension, MailParameter};
use lettre::{Address, Message};
use zeroize::Zeroizing;

use super::MailLanguage;
use super::render::RenderedMail;

/// The longest wait for the connection and for each reply.
pub const SMTP_TIMEOUT: Duration = Duration::from_secs(30);

/// How the connection is encrypted (`email_transports.security`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    /// Plain connect, then STARTTLS (port 587 / 25 / 2525).
    StartTls,
    /// TLS from the first byte (port 465).
    Tls,
}

/// Where and how to connect. `address` is the E9-checked address; `tls_name` is the host name the
/// certificate must carry.
#[derive(Clone)]
pub struct SmtpTarget {
    pub address: SocketAddr,
    pub tls_name: String,
    pub security: Security,
    /// User name and password; `None` = no AUTH.
    pub credentials: Option<(String, Zeroizing<String>)>,
    /// The local catcher of the demo (`MAIL_ALLOW_PLAINTEXT`): a server without STARTTLS is used in
    /// clear text. Never in staging or production.
    pub allow_plaintext: bool,
    /// The EHLO name: the sender's domain.
    pub hello_name: String,
}

impl std::fmt::Debug for SmtpTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpTarget")
            .field("security", &self.security)
            .field("credentials", &self.credentials.is_some())
            .finish_non_exhaustive()
    }
}

/// One mail, ready to send.
#[derive(Clone)]
pub struct OutgoingMail {
    pub from: Mailbox,
    pub reply_to: Option<Mailbox>,
    pub to: Address,
    /// `<id@domain>` (E11: the outbox id at the sender's domain).
    pub message_id: String,
    pub language: MailLanguage,
    pub rendered: RenderedMail,
}

/// The step of the conversation where it stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpPhase {
    Connect,
    Tls,
    /// The server offers no TLS and clear text is not allowed (E9): nothing was sent.
    Plaintext,
    Auth,
    Mail,
    Rcpt,
    Data,
    /// The server answered the message content with a refusal.
    Content,
}

impl SmtpPhase {
    pub const fn code(self) -> &'static str {
        match self {
            SmtpPhase::Connect => "CONNECT",
            SmtpPhase::Tls => "TLS",
            SmtpPhase::Plaintext => "PLAINTEXT",
            SmtpPhase::Auth => "AUTH",
            SmtpPhase::Mail => "MAIL",
            SmtpPhase::Rcpt => "RCPT",
            SmtpPhase::Data => "DATA",
            SmtpPhase::Content => "CONTENT",
        }
    }
}

/// What happened to one mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendOutcome {
    Accepted,
    Refused {
        phase: SmtpPhase,
        /// The SMTP reply code, when the server answered.
        code: Option<u16>,
        /// A 5xx reply (or a mail that can never be built or sent as it is).
        permanent: bool,
        /// The enhanced status code at the start of the reply (RFC 3463, e.g. `5.1.1`), when the server
        /// sent one. Only these digits are read from the reply; its text is never kept.
        enhanced: Option<EnhancedStatus>,
    },
    /// The content went out and no reply came: it may have been delivered.
    OutcomeUnknown,
}

/// An RFC 3463 enhanced status code (`class.subject.detail`), e.g. `5.1.1` = no such mailbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnhancedStatus {
    pub class: u8,
    pub subject: u16,
    pub detail: u16,
}

impl EnhancedStatus {
    /// Reads `X.Y.Z` at the start of a reply text (digits only; anything else is `None`).
    pub fn parse_prefix(reply: &str) -> Option<Self> {
        let token = reply.trim_start().split([' ', '\t', '\r', '\n']).next()?;
        let mut parts = token.split('.');
        let class: u8 = parts.next()?.parse().ok()?;
        let subject: u16 = parts.next()?.parse().ok()?;
        let detail: u16 = parts.next()?.parse().ok()?;
        let in_range = matches!(class, 2 | 4 | 5) && subject <= 999 && detail <= 999;
        (parts.next().is_none() && in_range).then_some(EnhancedStatus {
            class,
            subject,
            detail,
        })
    }

    /// The refusal is about this one mailbox (RFC 3463 X.1.* address status, or X.2.1 mailbox
    /// disabled), not about the server, the sender or a policy (e.g. 5.7.1 relaying denied).
    pub const fn is_about_the_mailbox(self) -> bool {
        self.subject == 1 || (self.subject == 2 && self.detail == 1)
    }
}

/// The enhanced status code of a server reply. The reply text is read only for its leading digits
/// and dropped at once (s727-10: never logged or stored).
fn enhanced_of(error: &lettre::transport::smtp::Error) -> Option<EnhancedStatus> {
    let reply = std::error::Error::source(error)?.to_string();
    EnhancedStatus::parse_prefix(&reply)
}

impl SendOutcome {
    /// E10 + s752-1: a permanent refusal of the recipient's MAILBOX itself (5xx to RCPT with an
    /// enhanced status 5.1.x or 5.2.1). Only this suppresses the address; a server-wide or policy
    /// refusal (5.7.x, or no enhanced status at all) fails the mail and suppresses nothing.
    pub fn mailbox_refused(&self) -> bool {
        matches!(
            self,
            SendOutcome::Refused {
                phase: SmtpPhase::Rcpt,
                code: Some(500..=599),
                permanent: true,
                enhanced: Some(status),
            } if status.class == 5 && status.is_about_the_mailbox()
        )
    }

    /// The `last_result` code (spec 17 §5.4, A1 confirmed; `MESSAGE_REFUSED` added for a permanent
    /// refusal of DATA or of the content). `None` for an accepted mail.
    pub fn result_code(&self) -> Option<&'static str> {
        let SendOutcome::Refused {
            phase, permanent, ..
        } = self
        else {
            return match self {
                SendOutcome::OutcomeUnknown => Some("CONNECTION_LOST"),
                _ => None,
            };
        };
        Some(match (phase, permanent) {
            (SmtpPhase::Connect, _) => "CONNECT_FAILED",
            (SmtpPhase::Tls, _) => "TLS_FAILED",
            (SmtpPhase::Plaintext, _) => "PLAINTEXT_NOT_ALLOWED",
            (SmtpPhase::Auth, true) => "AUTH_FAILED",
            (SmtpPhase::Mail, true) => "SENDER_REFUSED",
            (SmtpPhase::Rcpt, true) => "RECIPIENT_REFUSED",
            (SmtpPhase::Data | SmtpPhase::Content, true) => "MESSAGE_REFUSED",
            (_, false) => "TEMPORARY_REFUSAL",
        })
    }

    /// D1 (orch 2026-12-26, ADR-0010 amendment): only a mail the server did not accept BEFORE
    /// receiving the content may be tried again automatically, and only after a temporary refusal.
    pub fn may_retry(&self) -> bool {
        matches!(
            self,
            SendOutcome::Refused { phase, permanent: false, .. } if *phase != SmtpPhase::Content
        )
    }
}

/// The port the worker sends through.
pub trait MailTransport: Send + Sync {
    fn send<'a>(
        &'a self,
        target: &'a SmtpTarget,
        mail: &'a OutgoingMail,
    ) -> BoxFuture<'a, SendOutcome>;
}

/// Builds the MIME message: `multipart/alternative` plain text + HTML (E4), `Auto-Submitted`
/// (RFC 3834), `Message-ID`, `Content-Language` (E11). lettre encodes headers and bodies.
pub fn build_message(mail: &OutgoingMail) -> Result<Message, lettre::error::Error> {
    let mut builder = Message::builder()
        .from(mail.from.clone())
        .to(Mailbox::new(None, mail.to.clone()))
        .subject(mail.rendered.subject.clone())
        .message_id(Some(mail.message_id.clone()))
        .date_now();
    if let Some(reply_to) = &mail.reply_to {
        builder = builder.reply_to(reply_to.clone());
    }
    let mut message = builder.multipart(MultiPart::alternative_plain_html(
        mail.rendered.text.clone(),
        mail.rendered.html.clone(),
    ))?;
    let headers = message.headers_mut();
    headers.insert_raw(HeaderValue::new(
        HeaderName::new_from_ascii_str("Auto-Submitted"),
        "auto-generated".to_owned(),
    ));
    headers.insert_raw(HeaderValue::new(
        HeaderName::new_from_ascii_str("Content-Language"),
        mail.language.tag().to_owned(),
    ));
    Ok(message)
}

/// The real client.
#[derive(Debug, Clone, Copy, Default)]
pub struct LettreTransport;

impl MailTransport for LettreTransport {
    fn send<'a>(
        &'a self,
        target: &'a SmtpTarget,
        mail: &'a OutgoingMail,
    ) -> BoxFuture<'a, SendOutcome> {
        Box::pin(send_in_steps(target, mail))
    }
}

fn refused(phase: SmtpPhase, error: &lettre::transport::smtp::Error) -> SendOutcome {
    SendOutcome::Refused {
        phase,
        code: error.status().map(u16::from),
        permanent: error.is_permanent(),
        enhanced: enhanced_of(error),
    }
}

/// A refusal of ours (never sent to the server): permanent, the same mail would fail again.
fn not_sendable(phase: SmtpPhase) -> SendOutcome {
    SendOutcome::Refused {
        phase,
        code: None,
        permanent: true,
        enhanced: None,
    }
}

async fn send_in_steps(target: &SmtpTarget, mail: &OutgoingMail) -> SendOutcome {
    let Ok(message) = build_message(mail) else {
        return not_sendable(SmtpPhase::Mail);
    };
    let content = message.formatted();
    let hello = ClientId::Domain(target.hello_name.clone());
    let Ok(tls) = TlsParameters::new(target.tls_name.clone()) else {
        return not_sendable(SmtpPhase::Tls);
    };
    let implicit = (target.security == Security::Tls).then(|| tls.clone());
    let connected = AsyncSmtpConnection::connect_tokio1(
        target.address,
        Some(SMTP_TIMEOUT),
        &hello,
        implicit,
        None,
    )
    .await;
    let mut connection = match connected {
        Ok(connection) => connection,
        Err(error) if error.is_tls() => return refused(SmtpPhase::Tls, &error),
        Err(error) => return refused(SmtpPhase::Connect, &error),
    };
    let outcome = converse(&mut connection, target, mail, &content, tls).await;
    if outcome != SendOutcome::OutcomeUnknown {
        let _ = connection.quit().await;
    }
    outcome
}

async fn converse(
    connection: &mut AsyncSmtpConnection,
    target: &SmtpTarget,
    mail: &OutgoingMail,
    content: &[u8],
    tls: TlsParameters,
) -> SendOutcome {
    if target.security == Security::StartTls {
        if connection.can_starttls() {
            let hello = ClientId::Domain(target.hello_name.clone());
            if let Err(error) = connection.starttls(tls, &hello).await {
                return refused(SmtpPhase::Tls, &error);
            }
        } else if !target.allow_plaintext {
            // E9: TLS is required; a server without STARTTLS is never used in clear text.
            return not_sendable(SmtpPhase::Plaintext);
        }
    }
    if let Some((user, password)) = &target.credentials {
        if !connection.is_encrypted() && !target.allow_plaintext {
            return not_sendable(SmtpPhase::Plaintext);
        }
        let credentials = Credentials::new(user.clone(), password.as_str().to_owned());
        if let Err(error) = connection
            .auth(&[Mechanism::Plain, Mechanism::Login], &credentials)
            .await
        {
            return refused(SmtpPhase::Auth, &error);
        }
    }
    let mut parameters = Vec::new();
    let needs_utf8 = !AsRef::<str>::as_ref(&mail.to).is_ascii()
        || !AsRef::<str>::as_ref(&mail.from.email).is_ascii();
    if needs_utf8 {
        if !connection
            .server_info()
            .supports_feature(Extension::SmtpUtfEight)
        {
            return not_sendable(SmtpPhase::Rcpt);
        }
        parameters.push(MailParameter::SmtpUtfEight);
    }
    if let Err(error) = connection
        .command(Mail::new(Some(mail.from.email.clone()), parameters))
        .await
    {
        return refused(SmtpPhase::Mail, &error);
    }
    if let Err(error) = connection.command(Rcpt::new(mail.to.clone(), vec![])).await {
        return refused(SmtpPhase::Rcpt, &error);
    }
    match connection.command(Data).await {
        Ok(reply) if reply.has_code(354) => {}
        Ok(_) => return not_sendable(SmtpPhase::Data),
        Err(error) => return refused(SmtpPhase::Data, &error),
    }
    // From here on the server may have the message.
    match connection.message(content).await {
        Ok(reply) if reply.is_positive() => SendOutcome::Accepted,
        Ok(_) => SendOutcome::OutcomeUnknown,
        Err(error) if error.is_permanent() || error.is_transient() => {
            refused(SmtpPhase::Content, &error)
        }
        Err(_) => SendOutcome::OutcomeUnknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail() -> OutgoingMail {
        OutgoingMail {
            from: "Synthetic HR <hr-notices@example.test>".parse().unwrap(),
            reply_to: Some("hr@example.test".parse().unwrap()),
            to: "person@example.test".parse().unwrap(),
            message_id: "<0190aaaa-bbbb-7ccc-8ddd-eeeeeeeeeeee@example.test>".to_owned(),
            language: MailLanguage::Ar,
            rendered: RenderedMail {
                subject: "شركة تجريبية - رسالة تجريبية".to_owned(),
                text: "مرحبًا،\n".to_owned(),
                html: "<p>مرحبًا،</p>".to_owned(),
            },
        }
    }

    #[test]
    fn the_message_has_both_parts_and_the_e11_headers() {
        let message = String::from_utf8(build_message(&mail()).unwrap().formatted()).unwrap();
        assert!(message.contains("Auto-Submitted: auto-generated\r\n"));
        assert!(message.contains("Content-Language: ar\r\n"));
        assert!(
            message.contains("Message-ID: <0190aaaa-bbbb-7ccc-8ddd-eeeeeeeeeeee@example.test>\r\n")
        );
        assert!(message.contains("multipart/alternative"));
        assert!(message.contains("text/plain"));
        assert!(message.contains("text/html"));
        assert!(message.contains("Reply-To: hr@example.test\r\n"));
        // Non-ASCII header and body text is encoded by lettre: the message itself is ASCII.
        assert!(message.is_ascii());
    }

    #[test]
    fn only_a_temporary_refusal_before_the_content_may_be_retried() {
        let refused = |phase, permanent| SendOutcome::Refused {
            phase,
            code: Some(if permanent { 550 } else { 451 }),
            permanent,
            enhanced: None,
        };
        for phase in [
            SmtpPhase::Connect,
            SmtpPhase::Tls,
            SmtpPhase::Auth,
            SmtpPhase::Mail,
            SmtpPhase::Rcpt,
            SmtpPhase::Data,
        ] {
            assert!(refused(phase, false).may_retry(), "{phase:?}");
            assert!(!refused(phase, true).may_retry(), "{phase:?}");
        }
        assert!(!refused(SmtpPhase::Content, false).may_retry());
        assert!(!SendOutcome::OutcomeUnknown.may_retry());
        assert!(!SendOutcome::Accepted.may_retry());
    }

    #[test]
    fn only_a_mailbox_refusal_of_the_recipient_suppresses() {
        let rcpt = |code, enhanced: &str| SendOutcome::Refused {
            phase: SmtpPhase::Rcpt,
            code: Some(code),
            permanent: code >= 500,
            enhanced: EnhancedStatus::parse_prefix(enhanced),
        };
        assert!(rcpt(550, "5.1.1 <x@example.test>: user unknown").mailbox_refused());
        assert!(rcpt(553, "5.1.3 bad address syntax").mailbox_refused());
        assert!(rcpt(550, "5.2.1 mailbox disabled").mailbox_refused());
        assert!(!rcpt(550, "5.7.1 relaying denied").mailbox_refused());
        assert!(!rcpt(552, "5.2.2 mailbox full").mailbox_refused());
        assert!(
            !rcpt(550, "no such user here").mailbox_refused(),
            "no enhanced status"
        );
        assert!(!rcpt(450, "4.1.1 try later").mailbox_refused());
        let sender = SendOutcome::Refused {
            phase: SmtpPhase::Mail,
            code: Some(550),
            permanent: true,
            enhanced: EnhancedStatus::parse_prefix("5.1.1 x"),
        };
        assert!(!sender.mailbox_refused());
        for bad in ["", "5.1", "5.1.1.1", "x.1.1", "3.1.1", "5.1.9999", "5.-1.1"] {
            assert_eq!(EnhancedStatus::parse_prefix(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_outcome_has_its_log_code() {
        let refused = |phase, permanent| SendOutcome::Refused {
            phase,
            code: None,
            permanent,
            enhanced: None,
        };
        let table = [
            (refused(SmtpPhase::Connect, false), "CONNECT_FAILED"),
            (refused(SmtpPhase::Tls, false), "TLS_FAILED"),
            (refused(SmtpPhase::Plaintext, true), "PLAINTEXT_NOT_ALLOWED"),
            (refused(SmtpPhase::Auth, true), "AUTH_FAILED"),
            (refused(SmtpPhase::Auth, false), "TEMPORARY_REFUSAL"),
            (refused(SmtpPhase::Mail, true), "SENDER_REFUSED"),
            (refused(SmtpPhase::Rcpt, true), "RECIPIENT_REFUSED"),
            (refused(SmtpPhase::Rcpt, false), "TEMPORARY_REFUSAL"),
            (refused(SmtpPhase::Data, true), "MESSAGE_REFUSED"),
            (refused(SmtpPhase::Content, true), "MESSAGE_REFUSED"),
            (SendOutcome::OutcomeUnknown, "CONNECTION_LOST"),
        ];
        for (outcome, code) in table {
            assert_eq!(outcome.result_code(), Some(code), "{outcome:?}");
        }
        assert_eq!(SendOutcome::Accepted.result_code(), None);
    }

    #[test]
    fn the_target_never_shows_its_password() {
        let target = SmtpTarget {
            address: "203.0.113.5:587".parse().unwrap(),
            tls_name: "smtp.example.test".to_owned(),
            security: Security::StartTls,
            credentials: Some((
                "user".to_owned(),
                Zeroizing::new("marker-password-1".to_owned()),
            )),
            allow_plaintext: false,
            hello_name: "example.test".to_owned(),
        };
        assert!(!format!("{target:?}").contains("marker-password-1"));
    }
}
