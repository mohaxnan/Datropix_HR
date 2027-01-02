//! Sending one outbox row (card T-0173 S2, job [`DELIVER_JOB`](super::outbox::DELIVER_JOB)): every
//! mail — notices, digests and the test mail of the settings page — goes out here.
//!
//! 1. Claim the row (`QUEUED` -> `SENDING`, one attempt more) in a short transaction. A row that is not
//!    `QUEUED` any more, or whose next attempt is not due yet (q752-3), is left alone, so a second job for
//!    the same row sends nothing and skips no wait.
//! 2. In the same transaction, decide whether there is anything to send: e-mail still on, a server saved
//!    and not paused, the member still ACTIVE (door `alerts_member_email`, else `SKIPPED` NOT_ACTIVE, E2),
//!    the address not suppressed (`SUPPRESSED`). Build the mail from codes (E1).
//! 3. Talk to the server with NO transaction open, step by step ([`super::smtp`]), so the E10 state is
//!    known exactly.
//! 4. Record the result: `SENT`; a refusal before the content (D1) -> `QUEUED` again after
//!    [`super::outbox::RETRY_DELAYS`], then `FAILED`; a 5xx to RCPT -> `FAILED` + the address suppressed;
//!    a 5xx to AUTH -> `FAILED` + the company's sending paused (`transport_state` AUTH_FAILED); a
//!    connection lost after the content -> `OUTCOME_UNKNOWN`, never sent again by the system.
//!
//! Only codes and the SMTP reply code are kept and logged: never the address, the subject, the body or
//! the server's reply text (s727-10: the reply is untrusted input).

use std::sync::Arc;

use audit::{Actor, RequestMeta};
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler};
use kernel::AppError;
use lettre::Address;
use lettre::message::Mailbox;
use secrets::{Keyring, SecretName};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::address::{self, AddressRefusal};
use super::failing;
use super::outbox::{
    EmailPurpose, EmailStatus, enqueue_delivery, finish, kind_counts_from_db, retry_delay,
};
use super::preferences::{EmailMode, StoredPreferences, of_member};
use super::render::{self, DigestPeriod, MailPurpose, MailRequest, PersonMode};
use super::settings::{
    EmailTransportKind, SmtpSecurity, TransportRow, TransportState, company_keys, transport,
};
use super::smtp::{MailTransport, OutgoingMail, Security, SendOutcome, SmtpPhase, SmtpTarget};
use super::{MailLanguage, MailPolicy, SMTP_PASSWORD_SECRET, email_kind};
use crate::{NotificationKind, query_failed};

/// The payload of [`DELIVER_JOB`](super::outbox::DELIVER_JOB): one id, never an address or a password (E8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliverPayload {
    pub outbox_id: Uuid,
}

/// The worker side of [`DELIVER_JOB`](super::outbox::DELIVER_JOB).
#[derive(Clone)]
pub struct DeliverHandler {
    /// Opens the stored SMTP password. `None` = this worker has no key: a server with a password
    /// cannot be used (the row is `FAILED` SECRET_UNAVAILABLE).
    pub keyring: Option<Arc<Keyring>>,
    pub transport: Arc<dyn MailTransport>,
    pub policy: MailPolicy,
    /// `WEB_ORIGIN`, without a trailing slash.
    pub web_origin: String,
}

/// A claimed row, as read when it was claimed.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Claimed {
    membership_id: Uuid,
    purpose: String,
    kind_counts: Value,
    notification_id: Option<Uuid>,
    attempts: i16,
}

/// Everything the send needs, read in the claiming transaction.
struct Prepared {
    outbox_id: Uuid,
    purpose: EmailPurpose,
    attempts: i16,
    server: TransportRow,
    credentials: Option<(String, Zeroizing<String>)>,
    mail: OutgoingMail,
}

/// What step 2 decided.
enum Step {
    /// The row was not `QUEUED` (another job had it): nothing to do.
    Nothing,
    /// The row got its final state without a connection.
    Ended,
    Send(Box<Prepared>),
}

/// One attempt's outcome, with the E9 refusal of the address when that stopped it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    pub outcome: SendOutcome,
    pub refused_address: Option<AddressRefusal>,
}

impl Attempt {
    /// The `last_result` code.
    pub fn result_code(&self) -> Option<&'static str> {
        match self.refused_address {
            Some(refusal) => Some(refusal.code()),
            None => self.outcome.result_code(),
        }
    }

    /// D1: tried again only after a refusal before the content; an address that resolves to a
    /// forbidden place never becomes allowed by waiting.
    pub fn may_retry(&self) -> bool {
        self.refused_address != Some(AddressRefusal::Forbidden) && self.outcome.may_retry()
    }
}

impl JobHandler for DeliverHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let payload: DeliverPayload = job.payload_as()?;
            let mut tx = job.begin().await?;
            let step = self
                .prepare(&mut tx, payload.outbox_id)
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "email delivery: preparing failed");
                    JobFailure::permanent("email delivery: preparing failed")
                })?;
            tx.commit().await?;
            let prepared = match step {
                Step::Nothing => return Ok(()),
                Step::Ended => {
                    tell_if_failed(job, payload.outbox_id).await;
                    return Ok(());
                }
                Step::Send(prepared) => prepared,
            };
            // No transaction is open while the worker talks to the mail server.
            let attempt = self.send(&prepared).await;
            log_attempt(&attempt, prepared.purpose);
            let mut tx = job.begin().await?;
            record(&mut tx, &prepared, attempt).await.map_err(|error| {
                tracing::error!(code = ?error.code, "email delivery: recording the result failed");
                JobFailure::permanent("email delivery: recording the result failed")
            })?;
            tx.commit().await?;
            tell_if_failed(job, payload.outbox_id).await;
            Ok(())
        })
    }
}

/// E10: when the row ended `FAILED` (never the test mail), the managers of the company's e-mail may be
/// told ([`super::failing`]). In its own transaction AFTER the result is committed, so the notice can
/// never undo or fail the recorded result; an error is logged and the job still succeeds. Idempotent:
/// once a Saudi day, whichever job or worker asks.
async fn tell_if_failed(job: &JobContext, outbox_id: Uuid) {
    let told = async {
        let mut tx = job.begin().await.map_err(AppError::from)?;
        let failed: Option<bool> = sqlx::query_scalar(
            "SELECT status = 'FAILED' AND purpose <> 'TEST' FROM email_outbox WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(outbox_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("read e-mail result"))?;
        if failed == Some(true) {
            failing::after_failure(&mut tx, chrono::Utc::now()).await?;
        }
        tx.commit().await.map_err(AppError::from)
    }
    .await;
    if let Err(error) = told {
        tracing::error!(code = ?error.code, "email delivery: the failing notice could not be written");
    }
}

fn log_attempt(attempt: &Attempt, purpose: EmailPurpose) {
    let purpose = purpose.db_value();
    match attempt.outcome {
        SendOutcome::Accepted => tracing::info!(purpose, "email accepted by the server"),
        SendOutcome::Refused { code, .. } => tracing::warn!(
            purpose,
            last_result = attempt.result_code().unwrap_or("UNKNOWN"),
            smtp_code = code,
            "email not accepted"
        ),
        SendOutcome::OutcomeUnknown => tracing::warn!(
            purpose,
            last_result = "CONNECTION_LOST",
            "email: connection lost after the content; it may have arrived"
        ),
    }
}

/// The kinds of this mail that somebody asked a mail for (`mail_asked`, T-0236): they go also when the company does not mail
/// the kind. A mail that HR sent again has the notices of the first one.
async fn asked_kinds(
    tx: &mut TenantTx,
    outbox_id: Uuid,
) -> Result<Vec<NotificationKind>, AppError> {
    let kinds: Vec<String> = sqlx::query_scalar(
        "WITH RECURSIVE mail AS ( \
           SELECT id, resent_from FROM email_outbox WHERE tenant_id = $1 AND id = $2 \
           UNION SELECT o.id, o.resent_from FROM email_outbox AS o JOIN mail ON o.id = mail.resent_from \
             WHERE o.tenant_id = $1) \
         SELECT DISTINCT n.kind FROM mail \
         JOIN email_outbox_items AS i ON i.tenant_id = $1 AND i.outbox_id = mail.id \
         JOIN notifications AS n ON n.tenant_id = $1 AND n.id = i.notification_id \
         WHERE n.mail_asked",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(outbox_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the asked kinds of a mail"))?;
    Ok(kinds
        .iter()
        .filter_map(|kind| NotificationKind::from_db(kind))
        .collect())
}

impl DeliverHandler {
    async fn prepare(&self, tx: &mut TenantTx, outbox_id: Uuid) -> Result<Step, AppError> {
        let claimed: Option<Claimed> = sqlx::query_as(
            "UPDATE email_outbox SET status = 'SENDING', attempts = attempts + 1, sending_since = now(), \
               next_attempt_at = NULL \
             WHERE tenant_id = $1 AND id = $2 AND status = 'QUEUED' \
               AND (next_attempt_at IS NULL OR next_attempt_at <= now()) \
             RETURNING membership_id, purpose, kind_counts, notification_id, attempts",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(outbox_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("claim email outbox row"))?;
        let Some(claimed) = claimed else {
            return Ok(Step::Nothing);
        };
        let Some(purpose) = EmailPurpose::from_db(&claimed.purpose) else {
            finish(tx, outbox_id, EmailStatus::Failed, "UNKNOWN_PURPOSE").await?;
            return Ok(Step::Ended);
        };
        let is_test = purpose == EmailPurpose::Test;
        let keys = company_keys(tx).await?;
        // The test mail works before e-mail is switched on (that is what it is for).
        if !is_test && (!keys.enabled || keys.transport != EmailTransportKind::Company) {
            finish(tx, outbox_id, EmailStatus::Skipped, "EMAIL_OFF").await?;
            return Ok(Step::Ended);
        }
        let Some(server) = transport(tx).await? else {
            finish(tx, outbox_id, EmailStatus::Failed, "NOT_CONFIGURED").await?;
            return Ok(Step::Ended);
        };
        if !is_test && server.transport_state == TransportState::AuthFailed.db_value() {
            finish(tx, outbox_id, EmailStatus::Failed, "SENDING_PAUSED").await?;
            return Ok(Step::Ended);
        }
        let asked = asked_kinds(tx, outbox_id).await?;
        let kinds: Vec<_> = kind_counts_from_db(&claimed.kind_counts)
            .into_iter()
            .filter(|(kind, _)| is_test || keys.kinds.contains(kind) || asked.contains(kind))
            .collect();
        if !is_test && kinds.is_empty() {
            finish(tx, outbox_id, EmailStatus::Skipped, "KIND_OFF").await?;
            return Ok(Step::Ended);
        }
        // E2: only an ACTIVE member of this company has an address; the hash check of a suppression runs
        // in the database, so the address is compared without being logged or stored.
        let (email, suppressed): (Option<String>, bool) = sqlx::query_as(
            "SELECT a.email, EXISTS (SELECT 1 FROM email_suppressions AS s \
                 WHERE s.tenant_id = $1 AND s.membership_id = $2 AND s.cleared_at IS NULL \
                   AND (s.reason = 'HR_MARKED' OR s.address_sha256 = sha256(convert_to(lower(a.email), 'UTF8')))) \
             FROM (SELECT alerts_member_email($2) AS email) AS a",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(claimed.membership_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read member address"))?;
        let Some(to) = email.and_then(|email| email.parse::<Address>().ok()) else {
            finish(tx, outbox_id, EmailStatus::Skipped, "NOT_ACTIVE").await?;
            return Ok(Step::Ended);
        };
        if suppressed {
            finish(tx, outbox_id, EmailStatus::Suppressed, "ADDRESS_SUPPRESSED").await?;
            return Ok(Step::Ended);
        }

        let preferences = of_member(tx, claimed.membership_id).await?;
        // s752-4: the member's choice as it is now. An optional kind he has muted, or any optional kind once
        // he switched e-mail off, is left out (also of an HR resend). A move to a digest does not take back a
        // notice already queued for him: the digest would not carry it any more.
        // The test mail and a digest are not touched (a test mail has no kinds at all).
        let is_notice = purpose == EmailPurpose::Notice;
        let kinds: Vec<_> = kinds
            .into_iter()
            .filter(|(kind, _)| !is_notice || !declined(&preferences, *kind))
            .collect();
        if is_notice && kinds.is_empty() {
            finish(tx, outbox_id, EmailStatus::Skipped, "KIND_OFF").await?;
            return Ok(Step::Ended);
        }
        let company = tenancy::settings::current_settings(tx).await?;
        let language = preferences
            .language
            .unwrap_or_else(|| MailLanguage::from_company_default(&company.default_language));
        // Empty when not set: the template then names "your company".
        let (name_ar, name_en) = tenancy::settings::company_display_names(tx).await?;
        let company_name = match language {
            MailLanguage::Ar => name_ar.as_str(),
            MailLanguage::En => name_en.as_str(),
        };
        let (mail_purpose, mode) = mail_shape(purpose, preferences.mode);
        let Ok(rendered) = render::render(&MailRequest {
            purpose: mail_purpose,
            kinds,
            notification_id: claimed.notification_id,
            mode,
            language,
            company_name: Some(company_name),
            has_reply_to: server.reply_to.is_some(),
            web_origin: &self.web_origin,
            tenant_id: *tx.tenant().tenant_id.as_uuid(),
        }) else {
            finish(tx, outbox_id, EmailStatus::Failed, "RENDER_FAILED").await?;
            return Ok(Step::Ended);
        };
        let Ok(credentials) = self.credentials(tx, &server).await else {
            finish(tx, outbox_id, EmailStatus::Failed, "SECRET_UNAVAILABLE").await?;
            return Ok(Step::Ended);
        };
        let (Ok(from_address), Ok(reply_to)) = (
            server.from_address.parse::<Address>(),
            server
                .reply_to
                .as_deref()
                .map(str::parse::<Address>)
                .transpose(),
        ) else {
            finish(tx, outbox_id, EmailStatus::Failed, "SENDER_INVALID").await?;
            return Ok(Step::Ended);
        };
        let from_name = match language {
            MailLanguage::Ar => server.from_name_ar.clone(),
            MailLanguage::En => server.from_name_en.clone(),
        };
        sqlx::query("UPDATE email_outbox SET language = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(outbox_id)
            .bind(language.db_value())
            .execute(&mut **tx)
            .await
            .map_err(query_failed("record e-mail language"))?;
        let mail = OutgoingMail {
            // E11: the outbox id at the sender's domain (a resend is a new row, so a new id).
            message_id: format!("<{outbox_id}@{}>", from_address.domain()),
            from: Mailbox::new(from_name, from_address),
            reply_to: reply_to.map(|address| Mailbox::new(None, address)),
            to,
            language,
            rendered,
        };
        Ok(Step::Send(Box::new(Prepared {
            outbox_id,
            purpose,
            attempts: claimed.attempts,
            server,
            credentials,
            mail,
        })))
    }

    async fn credentials(
        &self,
        tx: &mut TenantTx,
        server: &TransportRow,
    ) -> Result<Option<(String, Zeroizing<String>)>, AppError> {
        let Some(username) = &server.username else {
            return Ok(None);
        };
        if !server.password_set {
            return Ok(None);
        }
        let Some(keyring) = &self.keyring else {
            tracing::error!("email delivery: no keyring in this worker (SECRETS_KEK)");
            return Err(AppError::internal());
        };
        let name = SecretName::new(SMTP_PASSWORD_SECRET).map_err(AppError::from)?;
        let secret = keyring
            .get_secret(tx, &name, &Actor::System, &RequestMeta::default())
            .await?;
        let Some(secret) = secret else {
            return Ok(None);
        };
        let password = String::from_utf8(secret.to_vec()).map_err(|_| AppError::internal())?;
        Ok(Some((username.clone(), Zeroizing::new(password))))
    }

    async fn send(&self, prepared: &Prepared) -> Attempt {
        let server = &prepared.server;
        let refused = |refusal: Option<AddressRefusal>| Attempt {
            outcome: SendOutcome::Refused {
                phase: SmtpPhase::Connect,
                code: None,
                permanent: refusal != Some(AddressRefusal::Unresolvable),
                enhanced: None,
            },
            refused_address: refusal,
        };
        let Ok(port) = u16::try_from(server.port) else {
            return refused(None);
        };
        // E9 again at every connect: the name may point elsewhere now.
        let address = match address::resolve_checked(&server.host, port, self.policy).await {
            Ok(address) => address,
            Err(refusal) => return refused(Some(refusal)),
        };
        let security = match SmtpSecurity::from_db(&server.security) {
            Some(SmtpSecurity::Tls) => Security::Tls,
            _ => Security::StartTls,
        };
        let target = SmtpTarget {
            address,
            tls_name: server.host.clone(),
            security,
            credentials: prepared.credentials.clone(),
            allow_plaintext: self.policy.allow_local_catcher,
            hello_name: prepared.mail.from.email.domain().to_owned(),
        };
        Attempt {
            outcome: self.transport.send(&target, &prepared.mail).await,
            refused_address: None,
        }
    }
}

/// Whether the member no longer takes `kind` by e-mail: an optional kind he muted, or any optional kind
/// while his e-mail is off. A mandatory kind is never declined (E3).
fn declined(preferences: &StoredPreferences, kind: NotificationKind) -> bool {
    email_kind(kind) != Some(true)
        && (preferences.mode == EmailMode::Off || preferences.muted_kinds.contains(&kind))
}

/// The mail's shape and the mode its footer names. A digest row does not store its period: it is the
/// member's mode, read when the mail goes out (seconds after the digest was built); a member who left
/// DAILY / WEEKLY in between reads "daily". The footer of a digest always names its own period.
pub fn mail_shape(purpose: EmailPurpose, mode: EmailMode) -> (MailPurpose, PersonMode) {
    match (purpose, mode) {
        (EmailPurpose::Test, _) => (MailPurpose::Test, mode.person_mode()),
        (EmailPurpose::Notice, _) => (MailPurpose::Notice, mode.person_mode()),
        (EmailPurpose::Digest, EmailMode::Weekly) => (
            MailPurpose::Digest(DigestPeriod::Weekly),
            PersonMode::Weekly,
        ),
        (EmailPurpose::Digest, _) => (MailPurpose::Digest(DigestPeriod::Daily), PersonMode::Daily),
    }
}

/// Step 4: the row's state after the attempt (only while it is still `SENDING`: a row a sweep already
/// ended keeps that end), the suppression, the pause, and the test result of the settings page.
async fn record(tx: &mut TenantTx, prepared: &Prepared, attempt: Attempt) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let is_test = prepared.purpose == EmailPurpose::Test;
    let code = match attempt.outcome {
        SendOutcome::Refused { code, .. } => code
            .filter(|code| (200..=599).contains(code))
            .and_then(|code| i16::try_from(code).ok()),
        _ => None,
    };
    // The test mail is never tried again: the person on the settings page waits for its answer.
    let retry_after = (!is_test && attempt.may_retry())
        .then(|| retry_delay(prepared.attempts))
        .flatten();
    let status = match (attempt.outcome, retry_after) {
        (SendOutcome::Accepted, _) => EmailStatus::Sent,
        (SendOutcome::OutcomeUnknown, _) => EmailStatus::OutcomeUnknown,
        (SendOutcome::Refused { .. }, Some(_)) => EmailStatus::Queued,
        (SendOutcome::Refused { .. }, None) => EmailStatus::Failed,
    };
    let wait_seconds = retry_after.map(|wait| i32::try_from(wait.as_secs()).unwrap_or(i32::MAX));
    let next: Option<Option<chrono::DateTime<chrono::Utc>>> = sqlx::query_scalar(
        "UPDATE email_outbox SET status = $3, last_result = $4, smtp_code = $5, sending_since = NULL, \
           sent_at = CASE WHEN $3 = 'SENT' THEN now() ELSE sent_at END, \
           next_attempt_at = CASE WHEN $6::integer IS NULL THEN NULL ELSE now() + make_interval(secs => $6) END \
         WHERE tenant_id = $1 AND id = $2 AND status = 'SENDING' RETURNING next_attempt_at",
    )
    .bind(tenant)
    .bind(prepared.outbox_id)
    .bind(status.db_value())
    .bind(attempt.result_code())
    .bind(code)
    .bind(wait_seconds)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("record e-mail result"))?;
    if let Some(Some(run_at)) = next {
        enqueue_delivery(tx, prepared.outbox_id, Some(run_at)).await?;
    }
    // E10 + s752-1: only a permanent refusal of the mailbox itself suppresses the address; a 5.7.x
    // policy refusal or one without an enhanced status fails this mail and suppresses nothing.
    if attempt.outcome.mailbox_refused() {
        suppress(tx, prepared).await?;
    }
    // E10: the server refused the sign-in; no more connects until HR saves the server again.
    if !is_test
        && matches!(
            attempt.outcome,
            SendOutcome::Refused {
                phase: SmtpPhase::Auth,
                code: Some(_),
                permanent: true,
                ..
            }
        )
    {
        record_state(tx, &prepared.server, TransportState::AuthFailed).await?;
    }
    if is_test {
        let state = match attempt.outcome {
            SendOutcome::Accepted => TransportState::Ok,
            SendOutcome::Refused {
                phase: SmtpPhase::Auth,
                permanent: true,
                ..
            } => TransportState::AuthFailed,
            _ => TransportState::Unreachable,
        };
        record_state(tx, &prepared.server, state).await?;
    }
    Ok(())
}

/// The SHA-256 of an address as `email_suppressions.address_sha256` holds it (lower case, UTF-8); the
/// check in [`DeliverHandler::prepare`] computes the same in the database.
fn address_sha256(address: &Address) -> Vec<u8> {
    Sha256::digest(AsRef::<str>::as_ref(address).to_lowercase().as_bytes()).to_vec()
}

/// A permanent refusal of the address this mail went to. Only its SHA-256 is sent to the database
/// (s752-2): the address itself is never a statement parameter, so no statement log can print it.
async fn suppress(tx: &mut TenantTx, prepared: &Prepared) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO email_suppressions (tenant_id, membership_id, reason, address_sha256) \
         SELECT o.tenant_id, o.membership_id, 'PERMANENT_REFUSAL', $3 \
         FROM email_outbox AS o WHERE o.tenant_id = $1 AND o.id = $2 \
         ON CONFLICT (tenant_id, membership_id, reason, address_sha256) WHERE cleared_at IS NULL DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(prepared.outbox_id)
    .bind(address_sha256(&prepared.mail.to))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("suppress an e-mail address"))?;
    Ok(())
}

/// Writes the server's state, unless the server was changed or removed meanwhile (then the result is
/// about settings that no longer exist).
async fn record_state(
    tx: &mut TenantTx,
    tested: &TransportRow,
    state: TransportState,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE email_transports SET transport_state = $2, \
           verified_at = CASE WHEN $2 = 'OK' THEN now() ELSE verified_at END \
         WHERE tenant_id = $1 AND host = $3 AND port = $4 AND security = $5 \
           AND username IS NOT DISTINCT FROM $6 AND from_address = $7",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(state.db_value())
    .bind(&tested.host)
    .bind(tested.port)
    .bind(&tested.security)
    .bind(&tested.username)
    .bind(&tested.from_address)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("record e-mail server state"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::outbox::DELIVER_JOB;
    use super::*;

    #[test]
    fn the_payload_holds_one_id_only() {
        let payload = serde_json::to_value(DeliverPayload {
            outbox_id: Uuid::from_u128(1),
        })
        .unwrap();
        let keys: Vec<&String> = payload.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["outbox_id"]);
        assert_eq!(DELIVER_JOB.as_str(), "alerts.email.deliver");
    }

    /// s752-2: the hash is the one PostgreSQL computes for `sha256(convert_to(lower(email), 'UTF8'))`
    /// (the suppression check); upper and lower case are one address.
    #[test]
    fn a_suppression_holds_the_sha256_of_the_lower_case_address() {
        let hex = |bytes: Vec<u8>| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let lower: Address = "staff@example.com".parse().unwrap();
        let mixed: Address = "Staff@Example.COM".parse().unwrap();
        assert_eq!(address_sha256(&lower), address_sha256(&mixed));
        assert_eq!(
            hex(address_sha256(&lower)),
            "793c70b36612c39d122ada0306b6be2713279e904571977372e4c769e784b72a"
        );
    }

    /// s752-4: only an optional kind is declined, by a mute or by e-mail off; never by a digest mode.
    #[test]
    fn a_member_declines_only_optional_kinds() {
        let letter = NotificationKind::LetterReady;
        let approval = NotificationKind::ApprovalWaiting;
        let with = |mode, muted: &[NotificationKind]| StoredPreferences {
            language: None,
            mode,
            muted_kinds: muted.to_vec(),
        };
        assert!(!declined(&with(EmailMode::Instant, &[]), letter));
        assert!(declined(&with(EmailMode::Instant, &[letter]), letter));
        assert!(declined(&with(EmailMode::Off, &[]), letter));
        assert!(!declined(&with(EmailMode::Daily, &[]), letter));
        assert!(!declined(&with(EmailMode::Weekly, &[]), letter));
        assert!(!declined(&with(EmailMode::Off, &[approval]), approval));
        assert!(!declined(&with(EmailMode::Instant, &[approval]), approval));
    }

    #[test]
    fn a_digest_row_is_mailed_as_a_digest_of_its_period() {
        assert_eq!(
            mail_shape(EmailPurpose::Digest, EmailMode::Daily),
            (MailPurpose::Digest(DigestPeriod::Daily), PersonMode::Daily)
        );
        assert_eq!(
            mail_shape(EmailPurpose::Digest, EmailMode::Weekly),
            (
                MailPurpose::Digest(DigestPeriod::Weekly),
                PersonMode::Weekly
            )
        );
        assert_eq!(
            mail_shape(EmailPurpose::Digest, EmailMode::Instant),
            (MailPurpose::Digest(DigestPeriod::Daily), PersonMode::Daily)
        );
        assert_eq!(
            mail_shape(EmailPurpose::Notice, EmailMode::Off),
            (MailPurpose::Notice, PersonMode::Off)
        );
        assert_eq!(
            mail_shape(EmailPurpose::Test, EmailMode::Instant),
            (MailPurpose::Test, PersonMode::Instant)
        );
    }

    #[test]
    fn a_forbidden_address_is_final_an_unresolvable_one_is_tried_again() {
        let connect = |permanent, refusal| Attempt {
            outcome: SendOutcome::Refused {
                phase: SmtpPhase::Connect,
                code: None,
                permanent,
                enhanced: None,
            },
            refused_address: refusal,
        };
        let forbidden = connect(true, Some(AddressRefusal::Forbidden));
        assert!(!forbidden.may_retry());
        assert_eq!(forbidden.result_code(), Some("FORBIDDEN_ADDRESS"));
        let unresolvable = connect(false, Some(AddressRefusal::Unresolvable));
        assert!(unresolvable.may_retry());
        assert_eq!(unresolvable.result_code(), Some("UNRESOLVABLE"));
        let network = connect(false, None);
        assert!(network.may_retry());
        assert_eq!(network.result_code(), Some("CONNECT_FAILED"));
    }
}
