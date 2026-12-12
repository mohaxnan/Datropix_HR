//! The post-approval action (card T-0123): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`]. APPROVED renders the letter (template as it is NOW, people
//! data as of today) and stores the PDF + the verification hash: ISSUED. REJECTED / CANCELLED
//! close the request.
//!
//! Idempotent: a letter that is no longer PENDING with that request is left alone (the row is
//! locked while the job decides). Events of other modules are ignored. A render failure fails the
//! job (retried); the letter stays PENDING meanwhile.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use crate::letters::LetterStatus;
use crate::render::{LetterRequest, render};
use crate::{Language, LetterType, MODULE, templates};

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("letters.letter.decided");

#[derive(Debug, Deserialize)]
struct Payload {
    event_type: String,
    event: Event,
}

#[derive(Debug, Deserialize)]
struct Event {
    request_id: Uuid,
    module: Option<String>,
    entity_ref: Option<Uuid>,
}

/// What a decision event did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Moved(LetterStatus),
    /// Not a letters event, unknown letter, or already decided.
    Ignored,
}

/// The [`DECISION_JOB`] handler (registered and subscribed in `bins/worker`). `web_origin` is the
/// public web address the QR code points to (`<origin>/verify/<code>`).
#[derive(Debug, Clone)]
pub struct DecisionHandler {
    pub web_origin: String,
}

impl JobHandler for DecisionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { apply(job, &self.web_origin).await.map(|_| ()) })
    }
}

/// Applies one decision event (see the module docs).
pub async fn apply(job: &JobContext, web_origin: &str) -> Result<Applied, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let next = match payload.event_type.as_str() {
        "request.approved" => LetterStatus::Issued,
        "request.rejected" => LetterStatus::Rejected,
        "request.cancelled" => LetterStatus::Cancelled,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(letter_id)) =
        (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    let mut tx = job.begin().await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let row = sqlx::query(
        "SELECT status, employee_id, letter_type, language, addressee, purpose FROM hr_letters \
         WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 FOR UPDATE",
    )
    .bind(tenant)
    .bind(letter_id)
    .bind(payload.event.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some(row) = row else {
        return Ok(Applied::Ignored);
    };
    let status: String = row.try_get("status").map_err(failed)?;
    if status != LetterStatus::Pending.db_value() {
        return Ok(Applied::Ignored);
    }
    if next != LetterStatus::Issued {
        sqlx::query(
            "UPDATE hr_letters SET status = $3, decided_at = now() WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(letter_id)
        .bind(next.db_value())
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
        tx.commit().await?;
        tracing::info!(letter_id = %letter_id, status = next.db_value(), "letter decided");
        return Ok(Applied::Moved(next));
    }
    let decode = |column: &str| -> Result<String, JobFailure> {
        row.try_get::<String, _>(column).map_err(failed)
    };
    let request = LetterRequest {
        id: letter_id,
        employee_id: row.try_get("employee_id").map_err(failed)?,
        letter_type: LetterType::from_db(&decode("letter_type")?)
            .ok_or_else(|| JobFailure::permanent("unknown letter type"))?,
        language: Language::from_db(&decode("language")?)
            .ok_or_else(|| JobFailure::permanent("unknown language"))?,
        addressee: row.try_get("addressee").map_err(failed)?,
        purpose: row.try_get("purpose").map_err(failed)?,
    };
    let issued_on = approvals::saudi_date(chrono::Utc::now());
    let template = templates::find(&mut tx, request.letter_type, request.language)
        .await
        .map_err(|_| JobFailure::retry("letter template unavailable"))?;
    let rendered = render(&mut tx, &request, &template, issued_on, web_origin)
        .await
        .map_err(|_| JobFailure::retry("letter render failed"))?;
    sqlx::query(
        "UPDATE hr_letters SET status = 'ISSUED', decided_at = now(), issued_at = now(), issued_on = $3, \
         template_id = $4, pdf = $5, pdf_sha256 = $6, verification_hash = $7 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(letter_id)
    .bind(issued_on)
    .bind(template.id)
    .bind(&rendered.pdf)
    .bind(&rendered.pdf_sha256)
    .bind(&rendered.verification_hash)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    // LETTER_READY to the employee's own user (T-0130).
    notify_ready(&mut tx, &request)
        .await
        .map_err(|_| JobFailure::retry("letter notification failed"))?;
    tx.commit().await?;
    tracing::info!(letter_id = %letter_id, bytes = rendered.pdf.len(), "letter issued");
    Ok(Applied::Moved(LetterStatus::Issued))
}

async fn notify_ready(
    tx: &mut db::TenantTx,
    request: &LetterRequest,
) -> Result<(), kernel::AppError> {
    let memberships = people::directory::memberships_of(tx, &[request.employee_id]).await?;
    let Some(membership) = memberships.get(&request.employee_id) else {
        return Ok(());
    };
    let notice = alerts::Notice::new(
        alerts::NotificationKind::LetterReady,
        alerts::EntityType::HrLetter,
        request.id,
    )
    .about(Some(request.employee_id))
    .with(alerts::NotificationParams {
        letter_type: Some(request.letter_type.db_value().to_owned()),
        ..alerts::NotificationParams::default()
    });
    alerts::notify(tx, &notice, &[*membership]).await?;
    Ok(())
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
