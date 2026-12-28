//! The post-approval action (card T-0123; T-0176 S2): the approvals engine publishes
//! `request.approved` / `request.rejected` / `request.cancelled` in the deciding transaction; the
//! worker fans each one out to the job [`DECISION_JOB`]. REJECTED / CANCELLED close the request.
//! APPROVED issues the letter in ONE transaction:
//!
//! - the wording is the CURRENT version of the letter's kind and language (the letter records it,
//!   so later edits never change an issued letter), filled with people data as of today;
//! - a company kind whose wording prints a field with no value for the employee is not issued:
//!   ISSUE_FAILED with `MISSING_VALUE:<field key>` (rule L5); HR fixes the data and issues it again
//!   (`letters::reissue` queues this job once more). The five built-in letters print "—" as before;
//! - a letter whose number another letter already carries is not issued either: ISSUE_FAILED with
//!   `NUMBER_TAKEN:<number>`; its series moves past the used numbers, so issuing it again works;
//! - the company letter number is taken under the counter's lock (rule L8), the classes of
//!   protected data the letter prints are stored (rule L4), and the issue is audited by the System
//!   actor with kind, version, number, PDF hash and classes, never a value (rule L9).
//!
//! Idempotent: a letter that is no longer PENDING (or ISSUE_FAILED, for an approval) with that
//! request is left alone (the row is locked while the job decides). Events of other modules are
//! ignored. A render failure fails the job (retried) and rolls the number back; the letter stays
//! as it was meanwhile.

use std::collections::{BTreeMap, BTreeSet};

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::classes::{FieldClass, classes_of};
use crate::kinds::{LetterTemplateVersion, TemplateText};
use crate::letters::{LetterStatus, MISSING_VALUE, NUMBER_TAKEN};
use crate::numbering::Assigned;
use crate::render::{KindPrint, LetterRequest, Rendered, reference, render, render_kind};
use crate::templates::LetterTemplate;
use crate::{Language, LetterType, MODULE, answers, kinds, numbering, templates};

pub const LETTER_ISSUED: Action = Action::new("letters.letter.issue");
pub const LETTER_ISSUE_FAILED: Action = Action::new("letters.letter.issue_failed");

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

/// The request part of a letter row.
struct Asked {
    id: Uuid,
    approval_request_id: Uuid,
    employee_id: Uuid,
    kind_code: String,
    language: Language,
    addressee: Option<String>,
    purpose: Option<String>,
    answers: BTreeMap<String, String>,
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
        "SELECT status, employee_id, letter_type, language, addressee, purpose, answers FROM hr_letters \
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
    let waiting = status == LetterStatus::Pending.db_value();
    // An approved letter whose issue failed is issued again by the same event (`letters::reissue`).
    let failed_before =
        next == LetterStatus::Issued && status == LetterStatus::IssueFailed.db_value();
    if !waiting && !failed_before {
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
    let language: String = row.try_get("language").map_err(failed)?;
    let given: Option<serde_json::Value> = row.try_get("answers").map_err(failed)?;
    let asked = Asked {
        id: letter_id,
        approval_request_id: payload.event.request_id,
        employee_id: row.try_get("employee_id").map_err(failed)?,
        kind_code: row.try_get("letter_type").map_err(failed)?,
        language: Language::from_db(&language)
            .ok_or_else(|| JobFailure::permanent("unknown language"))?,
        addressee: row.try_get("addressee").map_err(failed)?,
        purpose: row.try_get("purpose").map_err(failed)?,
        answers: given
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| JobFailure::permanent("unreadable letter answers"))?
            .unwrap_or_default(),
    };
    let issued_on = approvals::saudi_date(chrono::Utc::now());
    let outcome = issue(&mut tx, &asked, issued_on, web_origin).await?;
    tx.commit().await?;
    match &outcome {
        Outcome::Issued { bytes } => {
            tracing::info!(letter_id = %letter_id, bytes, "letter issued");
            Ok(Applied::Moved(LetterStatus::Issued))
        }
        Outcome::Failed => {
            // The letter id only: the reason is on the row and in the audit.
            tracing::warn!(letter_id = %letter_id, "letter issue failed");
            Ok(Applied::Moved(LetterStatus::IssueFailed))
        }
    }
}

enum Outcome {
    Issued { bytes: usize },
    Failed,
}

/// What a letter is printed from.
struct Printed {
    rendered: Rendered,
    template_id: Option<Uuid>,
    version: LetterTemplateVersion,
    classes: BTreeSet<FieldClass>,
    number: Option<String>,
}

fn unavailable(what: &'static str) -> impl FnOnce(kernel::AppError) -> JobFailure {
    move |_| JobFailure::retry(what)
}

/// Issues the locked letter `asked` in `tx` (see the module docs).
async fn issue(
    tx: &mut db::TenantTx,
    asked: &Asked,
    issued_on: NaiveDate,
    web_origin: &str,
) -> Result<Outcome, JobFailure> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let builtin = LetterType::from_db(&asked.kind_code);
    if builtin.is_some() {
        // A letter requested before the kinds existed: its kind and version 1 are written now.
        templates::ensure_defaults(tx)
            .await
            .map_err(unavailable("letter template unavailable"))?;
        kinds::ensure_builtin(tx)
            .await
            .map_err(unavailable("letter kind unavailable"))?;
    }
    let version = kinds::current_version(tx, &asked.kind_code, asked.language)
        .await
        .map_err(unavailable("letter wording unavailable"))?
        .ok_or_else(|| JobFailure::permanent("the letter kind has no wording"))?;
    let facts = people::letters::letter_facts(tx, asked.employee_id, issued_on)
        .await
        .map_err(unavailable("letter facts unavailable"))?
        .ok_or_else(|| JobFailure::permanent("unknown employee"))?;
    let wording = [
        version.header.as_str(),
        version.title.as_str(),
        version.body.as_str(),
        version.footer.as_str(),
    ]
    .join("\n");
    let classes = classes_of(&asked.kind_code, &wording);
    let printed = match builtin {
        Some(letter_type) => {
            let number = match numbering::assign(tx, facts.legal_entity_id, issued_on)
                .await
                .map_err(unavailable("letter number unavailable"))?
            {
                Assigned::Off => None,
                Assigned::Number(number) => Some(number),
                Assigned::Taken(number) => {
                    fail(tx, asked, &version, &format!("{NUMBER_TAKEN}:{number}")).await?;
                    return Ok(Outcome::Failed);
                }
            };
            let request = LetterRequest {
                id: asked.id,
                employee_id: asked.employee_id,
                letter_type,
                language: asked.language,
                addressee: asked.addressee.clone(),
                purpose: asked.purpose.clone(),
                number: number.clone(),
            };
            // The head row gives its id only. The text is the version's: the one the stored
            // version and classes describe, whatever is saved on the head row meanwhile.
            let head = templates::find(tx, letter_type, asked.language)
                .await
                .map_err(unavailable("letter template unavailable"))?;
            let template = LetterTemplate {
                title: version.title.clone(),
                body: version.body.clone(),
                ..head
            };
            let rendered = render(tx, &request, &template, issued_on, web_origin)
                .await
                .map_err(unavailable("letter render failed"))?;
            Printed {
                rendered,
                template_id: Some(template.id),
                version,
                classes,
                number,
            }
        }
        None => {
            let kind = kinds::find(tx, &asked.kind_code)
                .await
                .map_err(unavailable("letter kind unavailable"))?
                .ok_or_else(|| JobFailure::permanent("unknown letter kind"))?;
            let (company_ar, company_en) = crate::render::company_of(tx, facts.legal_entity_id)
                .await
                .map_err(unavailable("letter company unavailable"))?;
            let calendar = crate::render::company_calendar(tx)
                .await
                .map_err(unavailable("company settings unavailable"))?;
            let style = kind.date_style.in_force(calendar);
            let answered =
                answers::printed(&kind.answer_fields, &asked.answers, style, asked.language);
            let text = TemplateText {
                title: version.title.clone(),
                body: version.body.clone(),
                header: version.header.clone(),
                footer: version.footer.clone(),
            };
            let values_with = |reference: &str| {
                crate::render::kind_values(
                    &KindPrint {
                        language: asked.language,
                        addressee: asked.addressee.as_deref(),
                        purpose: asked.purpose.as_deref(),
                        date_style: style,
                        answers: &answered,
                        reference,
                    },
                    &facts,
                    (&company_ar, &company_en),
                    issued_on,
                )
            };
            // Missing values are looked for BEFORE a number is taken: a failed issue uses none.
            let plain_reference = reference(asked.id);
            if let Some(key) = crate::render::missing_values(&text, &values_with(&plain_reference))
                .into_iter()
                .next()
            {
                fail(tx, asked, &version, &format!("{MISSING_VALUE}:{key}")).await?;
                return Ok(Outcome::Failed);
            }
            let number = match numbering::assign(tx, facts.legal_entity_id, issued_on)
                .await
                .map_err(unavailable("letter number unavailable"))?
            {
                Assigned::Off => None,
                Assigned::Number(number) => Some(number),
                Assigned::Taken(number) => {
                    fail(tx, asked, &version, &format!("{NUMBER_TAKEN}:{number}")).await?;
                    return Ok(Outcome::Failed);
                }
            };
            let printed_reference = number.clone().unwrap_or(plain_reference);
            let rendered = render_kind(
                asked.language,
                &text,
                &values_with(&printed_reference),
                (&company_ar, &company_en),
                &printed_reference,
                web_origin,
            )
            .await
            .map_err(unavailable("letter render failed"))?;
            Printed {
                rendered,
                template_id: None,
                version,
                classes,
                number,
            }
        }
    };
    let class_codes: Vec<&str> = printed.classes.iter().map(|class| class.code()).collect();
    sqlx::query(
        "UPDATE hr_letters SET status = 'ISSUED', decided_at = COALESCE(decided_at, now()), issued_at = now(), \
         issued_on = $3, template_id = $4, pdf = $5, pdf_sha256 = $6, verification_hash = $7, \
         template_version_id = $8, field_classes = $9, letter_number = $10, failure_code = NULL \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(asked.id)
    .bind(issued_on)
    .bind(printed.template_id)
    .bind(&printed.rendered.pdf)
    .bind(&printed.rendered.pdf_sha256)
    .bind(&printed.rendered.verification_hash)
    .bind(printed.version.id)
    .bind(&class_codes)
    .bind(printed.number.as_deref())
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    let sha256: String = printed
        .rendered
        .pdf_sha256
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    audit::record(
        tx,
        &Actor::System,
        &RequestMeta::default(),
        AuditEvent {
            action: LETTER_ISSUED,
            entity_type: "hr_letter",
            entity_id: Some(asked.id),
            before: None,
            // Codes, numbers and hashes only: never the text or a value of the letter.
            after: Some(json!({
                "employee_id": asked.employee_id, "letter_type": asked.kind_code,
                "language": asked.language, "template_version_no": printed.version.version_no,
                "letter_number": printed.number, "pdf_sha256": sha256,
                "field_classes": class_codes, "approval_request_id": asked.approval_request_id,
            })),
        },
    )
    .await
    .map_err(unavailable("letter audit failed"))?;
    // LETTER_READY to the employee's own user (T-0130).
    notify_ready(tx, asked)
        .await
        .map_err(unavailable("letter notification failed"))?;
    Ok(Outcome::Issued {
        bytes: printed.rendered.pdf.len(),
    })
}

/// Marks the locked letter ISSUE_FAILED with `failure_code` and audits it.
async fn fail(
    tx: &mut db::TenantTx,
    asked: &Asked,
    version: &LetterTemplateVersion,
    failure_code: &str,
) -> Result<(), JobFailure> {
    sqlx::query(
        "UPDATE hr_letters SET status = 'ISSUE_FAILED', decided_at = COALESCE(decided_at, now()), \
         failure_code = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(asked.id)
    .bind(failure_code)
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    audit::record(
        tx,
        &Actor::System,
        &RequestMeta::default(),
        AuditEvent {
            action: LETTER_ISSUE_FAILED,
            entity_type: "hr_letter",
            entity_id: Some(asked.id),
            before: None,
            after: Some(json!({
                "employee_id": asked.employee_id, "letter_type": asked.kind_code,
                "language": asked.language, "template_version_no": version.version_no,
                "failure_code": failure_code, "approval_request_id": asked.approval_request_id,
            })),
        },
    )
    .await
    .map_err(unavailable("letter audit failed"))?;
    Ok(())
}

async fn notify_ready(tx: &mut db::TenantTx, request: &Asked) -> Result<(), kernel::AppError> {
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
        // A notice takes enum-like codes only (at most 4 digits): a company code with more is
        // left out and the notice names no kind.
        letter_type: Some(request.kind_code.clone())
            .filter(|code| code.bytes().filter(u8::is_ascii_digit).count() <= 4),
        ..alerts::NotificationParams::default()
    });
    alerts::notify(tx, &notice, &[*membership]).await?;
    Ok(())
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
