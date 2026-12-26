//! The test mail of the settings page (card T-0173 S1, through the outbox since S2):
//! `POST /v1/alerts/email/test` writes one `email_outbox` row (purpose TEST) for the CALLER's own
//! membership and queues its delivery. The worker ([`super::deliver`]) reads the address (door
//! `alerts_member_email`, worker only), checks the host again (E9), sends it with the saved settings,
//! writes the result into `transport_state`, and the row shows it in the e-mail log. Never tried
//! again. At most [`TESTS_PER_HOUR`] an hour per company.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::Database;
use kernel::{AppError, ErrorCode, FieldError};
use serde::Serialize;
use uuid::Uuid;

use super::outbox::enqueue_delivery;
use crate::{EMAIL_MANAGE, query_failed};

/// Audit action of a test request (the id of the test, nothing else).
pub const TEST_REQUESTED: Action = Action::new("alerts.email.test");
/// Test mails per company and hour.
pub const TESTS_PER_HOUR: i16 = 5;

/// `202` of `POST /v1/alerts/email/test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailTestQueued {
    /// The id of this send: its row in the e-mail log, and the mail's `Message-ID`.
    pub outbox_id: Uuid,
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
    let test_id: Uuid = sqlx::query_scalar(
        "INSERT INTO email_outbox (tenant_id, membership_id, purpose, next_attempt_at) \
         VALUES ($1, $2, 'TEST', now()) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("queue a test mail"))?;
    enqueue_delivery(&mut tx, test_id, None).await?;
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
