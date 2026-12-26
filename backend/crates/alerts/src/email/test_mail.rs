//! The test mail of the settings page (card T-0173 S1): `POST /v1/alerts/email/test` queues one
//! mail to the CALLER's own login address; the worker reads the address (door
//! `alerts_member_email`, worker only), checks the host again (E9), sends it with the saved settings
//! and writes the result into `transport_state`. At most [`TESTS_PER_HOUR`] an hour per company.
//!
//! The job runs once (`Retry::Never`, ADR-0010: a mail is an external write). Its payload holds two
//! ids, never an address or a password (E8). The result is logged as a code (`last_result`, spec 17
//! §5.4) with the SMTP reply code — never the address, the subject or the server's reply text.

use std::sync::Arc;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::{Database, TenantTx};
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind, NewJob, Retry};
use kernel::{AppError, ErrorCode, FieldError};
use lettre::Address;
use lettre::message::Mailbox;
use secrets::{Keyring, SecretName};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::address;
use super::preferences::of_member;
use super::render::{self, MailPurpose, MailRequest, PersonMode};
use super::settings::{SmtpSecurity, TransportRow, TransportState, transport};
use super::smtp::{MailTransport, OutgoingMail, Security, SendOutcome, SmtpPhase, SmtpTarget};
use super::{MailLanguage, MailPolicy, SMTP_PASSWORD_SECRET};
use crate::{EMAIL_MANAGE, query_failed};

/// The job that sends one test mail.
pub const TEST_JOB: JobKind = JobKind::from_static("alerts.email.test");
/// Audit action of a test request (the id of the test, nothing else).
pub const TEST_REQUESTED: Action = Action::new("alerts.email.test");
/// Test mails per company and hour.
pub const TESTS_PER_HOUR: i16 = 5;

/// `202` of `POST /v1/alerts/email/test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailTestQueued {
    /// The id of this send. It is the mail's `Message-ID`; from slice 2 on, its row in the e-mail log.
    pub outbox_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TestPayload {
    test_id: Uuid,
    membership_id: Uuid,
}

/// Needs `alerts.email.manage`. 409 `smtp` NOT_CONFIGURED without a saved server; 429 after
/// [`TESTS_PER_HOUR`] tests in the hour.
pub async fn request(
    database: &Database,
    caller: &Caller<'_>,
    meta: &RequestMeta,
) -> Result<EmailTestQueued, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    // Counts within the hour that started with the first test (the row is locked by the UPDATE).
    let count: Option<i16> = sqlx::query_scalar(
        "UPDATE email_transports SET \
           test_count = CASE WHEN test_window_start IS NULL OR test_window_start <= now() - interval '1 hour' \
                        THEN 1 ELSE test_count + 1 END, \
           test_window_start = CASE WHEN test_window_start IS NULL OR test_window_start <= now() - interval '1 hour' \
                               THEN now() ELSE test_window_start END \
         WHERE tenant_id = $1 RETURNING test_count",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("count test mails"))?;
    let Some(count) = count else {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "No mail server is saved.".to_owned(),
            details: vec![FieldError {
                field: "smtp".to_owned(),
                code: "NOT_CONFIGURED".to_owned(),
            }],
        });
    };
    if count > TESTS_PER_HOUR {
        tracing::info!("email test refused: hourly limit");
        return Err(AppError::new(
            ErrorCode::RateLimited,
            "Too many test mails in the last hour.",
        ));
    }
    let test_id = Uuid::now_v7();
    let payload = TestPayload {
        test_id,
        membership_id: caller.principal.membership_id,
    };
    let payload = serde_json::to_value(&payload).map_err(|_| AppError::internal())?;
    jobs::enqueue(&mut tx, NewJob::new(TEST_JOB, payload).retry(Retry::Never))
        .await
        .map_err(|_| AppError::internal())?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TEST_REQUESTED,
            entity_type: "email_test",
            entity_id: Some(test_id),
            before: None,
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(EmailTestQueued { outbox_id: test_id })
}

/// The worker side of [`TEST_JOB`].
#[derive(Clone)]
pub struct TestMailHandler {
    /// Opens the stored SMTP password. `None` = this worker has no key: a server with a password
    /// cannot be tested (logged, state unchanged).
    pub keyring: Option<Arc<Keyring>>,
    pub transport: Arc<dyn MailTransport>,
    pub policy: MailPolicy,
    /// `WEB_ORIGIN`, without a trailing slash.
    pub web_origin: String,
}

/// Everything read in the first transaction.
struct Prepared {
    row: TransportRow,
    target_credentials: Option<(String, Zeroizing<String>)>,
    mail: OutgoingMail,
}

impl JobHandler for TestMailHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let payload: TestPayload = job.payload_as()?;
            let mut tx = job.begin().await?;
            let prepared = self.prepare(&mut tx, &payload).await.map_err(|error| {
                tracing::error!(code = ?error.code, "email test: reading the settings failed");
                JobFailure::permanent("email test: reading the settings failed")
            })?;
            tx.commit().await?;
            let Some(prepared) = prepared else {
                return Ok(());
            };
            // No transaction is open while the worker talks to the mail server.
            let outcome = self.send(&prepared).await;
            let state = match outcome {
                SendOutcome::Accepted => TransportState::Ok,
                SendOutcome::Refused {
                    phase: SmtpPhase::Auth,
                    permanent: true,
                    ..
                } => TransportState::AuthFailed,
                _ => TransportState::Unreachable,
            };
            match outcome {
                SendOutcome::Accepted => tracing::info!("email test: accepted by the server"),
                SendOutcome::Refused { code, .. } => tracing::warn!(
                    last_result = outcome.result_code().unwrap_or("UNKNOWN"),
                    smtp_code = code,
                    "email test: not accepted"
                ),
                SendOutcome::OutcomeUnknown => tracing::warn!(
                    last_result = "CONNECTION_LOST",
                    "email test: connection lost after the content; it may have arrived"
                ),
            }
            let mut tx = job.begin().await?;
            record_state(&mut tx, &prepared.row, state)
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "email test: recording the result failed");
                    JobFailure::permanent("email test: recording the result failed")
                })?;
            tx.commit().await?;
            Ok(())
        })
    }
}

impl TestMailHandler {
    /// `None` when there is nothing to send (server removed, caller no longer active).
    async fn prepare(
        &self,
        tx: &mut TenantTx,
        payload: &TestPayload,
    ) -> Result<Option<Prepared>, AppError> {
        let Some(row) = transport(tx).await? else {
            tracing::info!("email test: no server saved any more");
            return Ok(None);
        };
        let email: Option<String> = sqlx::query_scalar("SELECT alerts_member_email($1)")
            .bind(payload.membership_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("read member address"))?;
        let Some(to) = email.and_then(|email| email.parse::<Address>().ok()) else {
            tracing::info!(last_result = "NOT_ACTIVE", "email test: skipped");
            return Ok(None);
        };
        let preferences = of_member(tx, payload.membership_id).await?;
        let company = tenancy::settings::current_settings(tx).await?;
        let language = preferences
            .language
            .unwrap_or_else(|| MailLanguage::from_company_default(&company.default_language));
        // Empty when not set: the template then names "your company".
        let (name_ar, name_en) = tenancy::settings::company_display_names(tx).await?;
        let company_name = match language {
            MailLanguage::Ar => Some(name_ar.as_str()),
            MailLanguage::En => Some(name_en.as_str()),
        };
        let rendered = render::render(&MailRequest {
            purpose: MailPurpose::Test,
            kinds: Vec::new(),
            notification_id: None,
            mode: PersonMode::Instant,
            language,
            company_name,
            has_reply_to: row.reply_to.is_some(),
            web_origin: &self.web_origin,
            tenant_id: *tx.tenant().tenant_id.as_uuid(),
        })
        .map_err(|_| AppError::internal())?;
        let target_credentials = self.credentials(tx, &row).await?;
        let from_address: Address = row.from_address.parse().map_err(|_| AppError::internal())?;
        let from_name = match language {
            MailLanguage::Ar => row.from_name_ar.clone(),
            MailLanguage::En => row.from_name_en.clone(),
        };
        let reply_to = match &row.reply_to {
            Some(reply) => Some(Mailbox::new(
                None,
                reply.parse::<Address>().map_err(|_| AppError::internal())?,
            )),
            None => None,
        };
        let mail = OutgoingMail {
            message_id: format!("<{}@{}>", payload.test_id, from_address.domain()),
            from: Mailbox::new(from_name, from_address),
            reply_to,
            to,
            language,
            rendered,
        };
        Ok(Some(Prepared {
            row,
            target_credentials,
            mail,
        }))
    }

    async fn credentials(
        &self,
        tx: &mut TenantTx,
        row: &TransportRow,
    ) -> Result<Option<(String, Zeroizing<String>)>, AppError> {
        let Some(username) = &row.username else {
            return Ok(None);
        };
        if !row.password_set {
            return Ok(None);
        }
        let Some(keyring) = &self.keyring else {
            tracing::error!("email test: no keyring in this worker (SECRETS_KEK)");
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

    async fn send(&self, prepared: &Prepared) -> SendOutcome {
        let row = &prepared.row;
        let Ok(port) = u16::try_from(row.port) else {
            return SendOutcome::Refused {
                phase: SmtpPhase::Connect,
                code: None,
                permanent: true,
            };
        };
        // E9 again at every connect: the name may point elsewhere now.
        let address = match address::resolve_checked(&row.host, port, self.policy).await {
            Ok(address) => address,
            Err(refusal) => {
                tracing::warn!(
                    last_result = refusal.code(),
                    "email test: the server address is refused"
                );
                return SendOutcome::Refused {
                    phase: SmtpPhase::Connect,
                    code: None,
                    permanent: true,
                };
            }
        };
        let security = match SmtpSecurity::from_db(&row.security) {
            Some(SmtpSecurity::Tls) => Security::Tls,
            _ => Security::StartTls,
        };
        let target = SmtpTarget {
            address,
            tls_name: row.host.clone(),
            security,
            credentials: prepared.target_credentials.clone(),
            allow_plaintext: self.policy.allow_local_catcher,
            hello_name: prepared.mail.from.email.domain().to_owned(),
        };
        self.transport.send(&target, &prepared.mail).await
    }
}

/// Writes the result, unless the server was changed or removed meanwhile (then the result is about
/// settings that no longer exist).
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
    .map_err(query_failed("record email test result"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_payload_holds_ids_only() {
        let payload = serde_json::to_value(TestPayload {
            test_id: Uuid::from_u128(1),
            membership_id: Uuid::from_u128(2),
        })
        .unwrap();
        let keys: Vec<&String> = payload.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["membership_id", "test_id"]);
    }
}
