//! HR letters (card T-0123): request (the letter row + its approvals request in ONE transaction)
//! → the decision job renders and stores the PDF (ISSUED) or closes the request (REJECTED /
//! CANCELLED) → HR may revoke an issued letter (the public check then answers "not valid").

use access::Caller;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::classes::{ClassView, SubjectCache};
use crate::render::reference;
use crate::{
    APPROVAL_TYPE_CODE, LETTER_READ, LETTER_REQUEST, LETTER_REQUEST_ON_BEHALF, LETTER_REVOKE,
    Language, LetterType, Letters, conflict, ensure_setup, field_error, invalid, query_failed,
    require_on_employee, templates,
};

pub const LETTER_REQUESTED: Action = Action::new("letters.letter.request");
pub const LETTER_REVOKED: Action = Action::new("letters.letter.revoke");
pub const LETTER_DOWNLOADED: Action = Action::new("letters.letter.download");
pub const MAX_ADDRESSEE: usize = 200;
pub const MAX_PURPOSE: usize = 500;

macro_rules! letter_columns {
    () => {
        "id, employee_id, letter_type, language, addressee, purpose, status, approval_request_id, issued_on, \
         issued_at, decided_at, revoked_at, created_at"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LetterStatus {
    /// Waiting for the approval decision.
    Pending,
    /// Approved: the PDF is ready.
    Issued,
    Rejected,
    Cancelled,
    /// Withdrawn by HR after issue: the public check answers "not valid".
    Revoked,
}

impl LetterStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            LetterStatus::Pending => "PENDING",
            LetterStatus::Issued => "ISSUED",
            LetterStatus::Rejected => "REJECTED",
            LetterStatus::Cancelled => "CANCELLED",
            LetterStatus::Revoked => "REVOKED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "PENDING" => Some(LetterStatus::Pending),
            "ISSUED" => Some(LetterStatus::Issued),
            "REJECTED" => Some(LetterStatus::Rejected),
            "CANCELLED" => Some(LetterStatus::Cancelled),
            "REVOKED" => Some(LetterStatus::Revoked),
            _ => None,
        }
    }
}

/// An HR letter (the PDF itself: `GET /v1/letters/{id}/pdf`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Letter {
    pub id: Uuid,
    /// Printed on the letter: `HR-` + 8 hex digits.
    pub reference: String,
    pub employee_id: Uuid,
    pub letter_type: LetterType,
    pub language: Language,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub addressee: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub purpose: Option<String>,
    pub status: LetterStatus,
    /// `/v1/approvals/requests/{id}`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub issued_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub issued_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterPage {
    pub items: Vec<Letter>,
    pub page: PageInfo,
}

/// A new letter request.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LetterInput {
    /// The employee; omit for yourself.
    pub employee_id: Option<Uuid>,
    pub letter_type: LetterType,
    pub language: Language,
    /// To whom (≤ 200 characters): required for EMBASSY (the country) and SALARY_TRANSFER (the bank).
    pub addressee: Option<String>,
    /// Why (≤ 500 characters): required for NOC.
    pub purpose: Option<String>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct LetterFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<LetterStatus>,
}

/// A downloaded PDF.
#[derive(Debug, Clone)]
pub struct LetterPdf {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// The cleaned (addressee, purpose) of a valid input (field errors otherwise).
fn check_input(input: &LetterInput) -> Result<(Option<String>, Option<String>), AppError> {
    let addressee = clean(input.addressee.as_deref());
    let purpose = clean(input.purpose.as_deref());
    let mut problems = Vec::new();
    match &addressee {
        Some(a) if a.chars().count() > MAX_ADDRESSEE => {
            problems.push(field_error("addressee", "TOO_LONG"));
        }
        None if input.letter_type.needs_addressee() => {
            problems.push(field_error("addressee", "REQUIRED"));
        }
        _ => {}
    }
    match &purpose {
        Some(p) if p.chars().count() > MAX_PURPOSE => {
            problems.push(field_error("purpose", "TOO_LONG"));
        }
        None if input.letter_type.needs_purpose() => {
            problems.push(field_error("purpose", "REQUIRED"));
        }
        _ => {}
    }
    if problems.is_empty() {
        Ok((addressee, purpose))
    } else {
        Err(AppError::validation(problems))
    }
}

// --- request ------------------------------------------------------------------------------------

/// Self: `letters.letter.request`; for another employee: `letters.letter.request_on_behalf` with
/// a scope covering him. The approvals permissions apply as well. Refused: an inactive employee
/// (`INACTIVE`: v1 letters are for active employees), an inactive template
/// (`TEMPLATE_INACTIVE`), a salary letter without a contract (`NO_CONTRACT`). Audited (no
/// addressee / purpose text in the audit row).
pub async fn request(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LetterInput,
) -> Result<Letter, AppError> {
    let (addressee, purpose) = check_input(input)?;
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, input.employee_id).await?;
    if !employee.active {
        return Err(invalid("employee_id", "INACTIVE"));
    }
    ensure_setup(&mut tx).await?;
    let template = templates::find(&mut tx, input.letter_type, input.language).await?;
    if !template.active {
        return Err(invalid("letter_type", "TEMPLATE_INACTIVE"));
    }
    if input.letter_type.shows_salary() {
        let facts = people::letters::letter_facts(&mut tx, employee.id, today)
            .await?
            .ok_or_else(AppError::internal)?;
        if facts.contract.is_none() {
            return Err(invalid("employee_id", "NO_CONTRACT"));
        }
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language, addressee, purpose, \
         requested_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(input.letter_type.db_value())
    .bind(input.language.db_value())
    .bind(addressee.as_deref())
    .bind(purpose.as_deref())
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert letter"))?;
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(employee.id),
            entity_ref: Some(id),
            // Never the purpose or the addressee (T-0194): a decider without `letters.letter.read`
            // reads the facts too; the letter itself has them.
            facts: Some(json!({
                "letter_type": input.letter_type.db_value(), "language": input.language.db_value(),
            })),
        },
    )
    .await?;
    sqlx::query("UPDATE hr_letters SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(approval.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("link approval request"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LETTER_REQUESTED,
            entity_type: "hr_letter",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee.id, "letter_type": input.letter_type,
                "language": input.language, "approval_request_id": approval.id,
            })),
        },
    )
    .await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// The employee the request is for, with the permission checked.
async fn resolve_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<EmployeeFacts, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    match employee_id {
        Some(id) if Some(id) != own => {
            require_on_employee(tx, caller, LETTER_REQUEST_ON_BEHALF, id).await
        }
        _ => {
            caller.grants(tx, LETTER_REQUEST).await?;
            let own = own.ok_or_else(|| invalid("employee_id", "NOT_LINKED"))?;
            people::directory::employee_facts(tx, own)
                .await?
                .ok_or_else(AppError::internal)
        }
    }
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `letters.letter.read` on the letter's employee, and for a letter that prints pay (ID,
/// personal data) the matching right as well unless it is the caller's own ([`crate::classes`]).
/// 404 unknown or protected.
pub async fn get(module: &Letters, caller: &Caller<'_>, id: Uuid) -> Result<Letter, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LETTER_READ).await?;
    let letter = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LETTER_READ, letter.employee_id).await?;
    let view = ClassView::of(&mut tx, caller).await?;
    if !view
        .may_open(&mut tx, caller, &letter, &mut SubjectCache::default())
        .await?
    {
        return Err(AppError::not_found());
    }
    tx.commit().await?;
    Ok(letter)
}

/// With `employee_id`: needs `letters.letter.read` on that employee; without it: company-wide read
/// (scope ALL). Letters the caller may not open ([`crate::classes`]) are left out. Newest first.
pub async fn list(
    module: &Letters,
    caller: &Caller<'_>,
    filter: LetterFilter,
    page: &PageRequest,
) -> Result<LetterPage, AppError> {
    let mut after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match filter.employee_id {
        Some(employee) => {
            require_on_employee(&mut tx, caller, LETTER_READ, employee).await?;
        }
        None => caller.require(&mut tx, LETTER_READ).await?,
    }
    let view = ClassView::of(&mut tx, caller).await?;
    let mut subjects = SubjectCache::default();
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let mut items = Vec::new();
    // Hidden letters shorten a batch: read on until the page (+ 1 to know of more) is full.
    loop {
        let (after_at, after_id) = after.unzip();
        let rows = sqlx::query(concat!(
            "SELECT ",
            letter_columns!(),
            " FROM hr_letters WHERE tenant_id = $1 \
               AND ($2::uuid IS NULL OR employee_id = $2) AND ($3::text IS NULL OR status = $3) \
               AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5)) \
             ORDER BY created_at DESC, id DESC LIMIT $6"
        ))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(filter.employee_id)
        .bind(filter.status.map(LetterStatus::db_value))
        .bind(after_at)
        .bind(after_id)
        .bind(i64::from(page.limit) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list letters"))?;
        let batch = rows
            .iter()
            .map(to_letter)
            .collect::<Result<Vec<_>, _>>()
            .map_err(query_failed("decode letter"))?;
        let exhausted = batch.len() <= limit;
        after = batch
            .last()
            .map(|last| (last.created_at.as_datetime(), last.id));
        for letter in batch {
            if view
                .may_open(&mut tx, caller, &letter, &mut subjects)
                .await?
            {
                items.push(letter);
            }
        }
        if exhausted || items.len() > limit {
            break;
        }
    }
    tx.commit().await?;
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.created_at.as_datetime().timestamp_micros(),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(LetterPage { items, page })
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Needs `letters.letter.read` on the letter's employee, and for a letter that prints pay (ID,
/// personal data) the matching right as well unless it is the caller's own ([`crate::classes`]).
/// 404 unknown or protected; 409 `NOT_ISSUED` (pending, rejected, cancelled) or `REVOKED`.
/// Audited (who downloaded which letter, with the classes it prints).
pub async fn pdf(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<LetterPdf, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LETTER_READ).await?;
    let letter = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LETTER_READ, letter.employee_id).await?;
    let view = ClassView::of(&mut tx, caller).await?;
    if !view
        .may_open(&mut tx, caller, &letter, &mut SubjectCache::default())
        .await?
    {
        return Err(AppError::not_found());
    }
    let classes = view.classes(&letter);
    match letter.status {
        LetterStatus::Issued => {}
        LetterStatus::Revoked => {
            return Err(conflict("The letter was revoked.", "status", "REVOKED"));
        }
        _ => {
            return Err(conflict(
                "The letter is not issued.",
                "status",
                "NOT_ISSUED",
            ));
        }
    }
    let bytes: Vec<u8> =
        sqlx::query_scalar("SELECT pdf FROM hr_letters WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("read letter pdf"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LETTER_DOWNLOADED,
            entity_type: "hr_letter",
            entity_id: Some(id),
            before: None,
            // The classes only, never a value.
            after: Some(json!({ "employee_id": letter.employee_id, "field_classes": classes })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(LetterPdf {
        file_name: format!("{}.pdf", letter.reference),
        bytes,
    })
}

// --- revoke -------------------------------------------------------------------------------------

/// Needs `letters.letter.revoke` on the letter's employee. 404 unknown; 409 `NOT_ISSUED`. The
/// public check answers "not valid" from now on. Audited.
pub async fn revoke(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Letter, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LETTER_REVOKE).await?;
    sqlx::query("SELECT id FROM hr_letters WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock letter"))?;
    let letter = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LETTER_REVOKE, letter.employee_id).await?;
    if letter.status != LetterStatus::Issued {
        return Err(conflict(
            "Only an issued letter can be revoked.",
            "status",
            "NOT_ISSUED",
        ));
    }
    sqlx::query(
        "UPDATE hr_letters SET status = 'REVOKED', revoked_at = now(), revoked_by_membership_id = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("revoke letter"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LETTER_REVOKED,
            entity_type: "hr_letter",
            entity_id: Some(id),
            before: Some(json!({ "status": letter.status })),
            after: Some(json!({ "status": LetterStatus::Revoked })),
        },
    )
    .await?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(after)
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Letter>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        letter_columns!(),
        " FROM hr_letters WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find letter"))?;
    row.as_ref()
        .map(to_letter)
        .transpose()
        .map_err(query_failed("decode letter"))
}

fn to_letter(row: &sqlx::postgres::PgRow) -> Result<Letter, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(format!("unknown {what}").into());
    let letter_type: String = row.try_get("letter_type")?;
    let language: String = row.try_get("language")?;
    let status: String = row.try_get("status")?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let issued_on: Option<NaiveDate> = row.try_get("issued_on")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let id: Uuid = row.try_get("id")?;
    Ok(Letter {
        id,
        reference: reference(id),
        employee_id: row.try_get("employee_id")?,
        letter_type: LetterType::from_db(&letter_type).ok_or_else(|| decode("letter type"))?,
        language: Language::from_db(&language).ok_or_else(|| decode("language"))?,
        addressee: row.try_get("addressee")?,
        purpose: row.try_get("purpose")?,
        status: LetterStatus::from_db(&status).ok_or_else(|| decode("status"))?,
        approval_request_id: row.try_get("approval_request_id")?,
        issued_on: issued_on.map(CivilDate::from_naive),
        issued_at: at("issued_at")?,
        decided_at: at("decided_at")?,
        revoked_at: at("revoked_at")?,
        created_at: Timestamp::from_datetime(created),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(letter_type: LetterType) -> LetterInput {
        LetterInput {
            employee_id: None,
            letter_type,
            language: Language::Ar,
            addressee: None,
            purpose: None,
        }
    }

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect()
    }

    #[test]
    fn required_inputs_per_type() {
        assert_eq!(
            check_input(&input(LetterType::SalaryCertificate)).unwrap(),
            (None, None)
        );
        assert_eq!(
            codes(check_input(&input(LetterType::Embassy)).unwrap_err()),
            vec![("addressee".to_owned(), "REQUIRED".to_owned())]
        );
        assert_eq!(
            codes(check_input(&input(LetterType::SalaryTransfer)).unwrap_err()),
            vec![("addressee".to_owned(), "REQUIRED".to_owned())]
        );
        let mut noc = input(LetterType::Noc);
        noc.purpose = Some("   ".to_owned());
        assert_eq!(
            codes(check_input(&noc).unwrap_err()),
            vec![("purpose".to_owned(), "REQUIRED".to_owned())]
        );
        let mut long = input(LetterType::Experience);
        long.addressee = Some("x".repeat(MAX_ADDRESSEE + 1));
        long.purpose = Some("y".repeat(MAX_PURPOSE + 1));
        assert_eq!(
            codes(check_input(&long).unwrap_err()),
            vec![
                ("addressee".to_owned(), "TOO_LONG".to_owned()),
                ("purpose".to_owned(), "TOO_LONG".to_owned()),
            ]
        );
        let mut trimmed = input(LetterType::Embassy);
        trimmed.addressee = Some("  France ".to_owned());
        assert_eq!(
            check_input(&trimmed).unwrap(),
            (Some("France".to_owned()), None)
        );
    }

    #[test]
    fn statuses_round_trip() {
        for status in [
            LetterStatus::Pending,
            LetterStatus::Issued,
            LetterStatus::Rejected,
            LetterStatus::Cancelled,
            LetterStatus::Revoked,
        ] {
            assert_eq!(LetterStatus::from_db(status.db_value()), Some(status));
        }
    }
}
