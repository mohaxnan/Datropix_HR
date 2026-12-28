//! HR letters (card T-0123): request (the letter row + its approvals request in ONE transaction)
//! → the decision job renders and stores the PDF (ISSUED) or closes the request (REJECTED /
//! CANCELLED) → HR may revoke an issued letter (the public check then answers "not valid").

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::classes::{ClassView, FieldClass, SubjectCache};
use crate::kinds::{AnswerField, KindOrigin, LetterKind, TemplateText};
use crate::render::{KindPrint, reference};
use crate::{
    APPROVAL_TYPE_CODE, LETTER_READ, LETTER_REISSUE, LETTER_REQUEST, LETTER_REQUEST_ON_BEHALF,
    LETTER_REVOKE, Language, LetterType, Letters, MODULE, answers, conflict, ensure_setup,
    field_error, invalid, kinds, query_failed, require_on_employee, templates,
};

pub const LETTER_REQUESTED: Action = Action::new("letters.letter.request");
pub const LETTER_REVOKED: Action = Action::new("letters.letter.revoke");
pub const LETTER_DOWNLOADED: Action = Action::new("letters.letter.download");
pub const LETTER_REISSUED: Action = Action::new("letters.letter.reissue");
pub const MAX_ADDRESSEE: usize = 200;
pub const MAX_PURPOSE: usize = 500;
/// The start of `failure_code` when a field of the wording has no value (the key follows).
pub const MISSING_VALUE: &str = "MISSING_VALUE";
/// The start of `failure_code` when another letter already carries the number (it follows).
pub const NUMBER_TAKEN: &str = "NUMBER_TAKEN";

/// The letter row with the names of its kind and the number of the wording version it was
/// printed with.
macro_rules! letter_select {
    ($filter:literal) => {
        concat!(
            "SELECT l.id, l.employee_id, l.letter_type, l.language, l.addressee, l.purpose, l.status, \
                    l.approval_request_id, l.issued_on, l.issued_at, l.decided_at, l.revoked_at, l.created_at, \
                    l.answers, l.field_classes, l.letter_number, l.failure_code, \
                    k.name_ar AS kind_name_ar, k.name_en AS kind_name_en, v.version_no AS template_version_no \
             FROM hr_letters l \
             LEFT JOIN letter_kinds k ON k.tenant_id = l.tenant_id AND k.code = l.letter_type \
             LEFT JOIN letter_template_versions v ON v.tenant_id = l.tenant_id AND v.id = l.template_version_id \
             WHERE l.tenant_id = $1",
            $filter
        )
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
    /// Approved, but not issued (`failure_code`: a field without a value, or a used number): HR
    /// fixes the data and issues it again.
    IssueFailed,
}

impl LetterStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            LetterStatus::Pending => "PENDING",
            LetterStatus::Issued => "ISSUED",
            LetterStatus::Rejected => "REJECTED",
            LetterStatus::Cancelled => "CANCELLED",
            LetterStatus::Revoked => "REVOKED",
            LetterStatus::IssueFailed => "ISSUE_FAILED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "PENDING" => Some(LetterStatus::Pending),
            "ISSUED" => Some(LetterStatus::Issued),
            "REJECTED" => Some(LetterStatus::Rejected),
            "CANCELLED" => Some(LetterStatus::Cancelled),
            "REVOKED" => Some(LetterStatus::Revoked),
            "ISSUE_FAILED" => Some(LetterStatus::IssueFailed),
            _ => None,
        }
    }
}

/// An HR letter (the PDF itself: `GET /v1/letters/{id}/pdf`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Letter {
    pub id: Uuid,
    /// `HR-` + 8 hex digits of the id: printed on the letter unless it carries a `letter_number`.
    pub reference: String,
    pub employee_id: Uuid,
    /// The kind code: a built-in one (`SALARY_CERTIFICATE`, `EXPERIENCE`, `NOC`, `EMBASSY`,
    /// `SALARY_TRANSFER`) or the company's own `co_<slug>`.
    pub letter_type: String,
    pub kind_name_ar: String,
    pub kind_name_en: String,
    pub language: Language,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub addressee: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub purpose: Option<String>,
    /// The answers to the kind's questions (key → text as typed; a date as `YYYY-MM-DD`).
    pub answers: BTreeMap<String, String>,
    pub status: LetterStatus,
    /// `/v1/approvals/requests/{id}`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// The version of the wording the letter was printed with (`null` until issued).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub template_version_no: Option<i32>,
    /// The company letter number (`null`: not issued, or numbering was off).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub letter_number: Option<String>,
    /// The PDF can be downloaded (the letter is ISSUED).
    pub pdf_available: bool,
    /// For ISSUE_FAILED: `MISSING_VALUE:<field key>`, or `NUMBER_TAKEN:<number>` (another letter
    /// carries that number; issuing again takes a free one).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub failure_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub issued_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub issued_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    /// The classes stored when the letter was issued (`None`: not issued, or issued before they
    /// were stored). Never sent: who may open the letter is decided on the server.
    #[serde(skip)]
    pub(crate) stored_classes: Option<BTreeSet<FieldClass>>,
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
    /// The kind code, as `GET /v1/letters/requestable` lists it.
    pub letter_type: String,
    pub language: Language,
    /// To whom (≤ 200 characters): required when the kind says `needs_addressee`.
    pub addressee: Option<String>,
    /// Why (≤ 500 characters): required when the kind says `needs_purpose`.
    pub purpose: Option<String>,
    /// The answers to the kind's questions (`answer_fields`): key → text; a DATE as `YYYY-MM-DD`,
    /// a CHOICE as one of its options.
    #[serde(default)]
    pub answers: BTreeMap<String, String>,
}

/// A letter kind the caller may request for an employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestableKind {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub needs_addressee: bool,
    pub needs_purpose: bool,
    pub answer_fields: Vec<AnswerField>,
    /// The protected data the letter prints (`PAY`: "this letter shows the salary").
    pub includes: Vec<FieldClass>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestableKindList {
    pub items: Vec<RequestableKind>,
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

const LIST_LETTERS: &str = letter_select!(
    " AND ($2::uuid IS NULL OR l.employee_id = $2) AND ($3::text IS NULL OR l.status = $3) \
       AND ($4::timestamptz IS NULL OR (l.created_at, l.id) < ($4, $5)) \
     ORDER BY l.created_at DESC, l.id DESC LIMIT $6"
);
const ONE_LETTER: &str = letter_select!(" AND l.id = $2");

fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// The cleaned (addressee, purpose) of a valid input for a kind that needs them or not (field
/// errors otherwise).
fn check_input(
    input: &LetterInput,
    needs_addressee: bool,
    needs_purpose: bool,
) -> Result<(Option<String>, Option<String>), Vec<kernel::FieldError>> {
    let addressee = clean(input.addressee.as_deref());
    let purpose = clean(input.purpose.as_deref());
    let mut problems = Vec::new();
    match &addressee {
        Some(a) if a.chars().count() > MAX_ADDRESSEE => {
            problems.push(field_error("addressee", "TOO_LONG"));
        }
        None if needs_addressee => {
            problems.push(field_error("addressee", "REQUIRED"));
        }
        _ => {}
    }
    match &purpose {
        Some(p) if p.chars().count() > MAX_PURPOSE => {
            problems.push(field_error("purpose", "TOO_LONG"));
        }
        None if needs_purpose => {
            problems.push(field_error("purpose", "REQUIRED"));
        }
        _ => {}
    }
    if problems.is_empty() {
        Ok((addressee, purpose))
    } else {
        Err(problems)
    }
}

/// The protected classes the current wording of `kind` prints (both languages).
fn classes_of_kind(kind: &LetterKind) -> BTreeSet<FieldClass> {
    kind.field_classes
        .iter()
        .filter_map(|class| FieldClass::of_class(*class))
        .collect()
}

/// Why `kind` cannot be requested for `employee` by this caller, `None` when it can: `KIND_OFF`
/// (switched off), `NOT_ELIGIBLE` (not self-service for one's own request, or the employee is
/// outside the kind's audience), `FIELD_RIGHTS` (on behalf: the caller lacks the right to a class
/// of data the letter prints, rule L4).
#[allow(clippy::too_many_arguments)]
async fn refusal(
    module: &Letters,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    view: &ClassView,
    subjects: &mut SubjectCache,
    kind: &LetterKind,
    employee: Uuid,
    today: NaiveDate,
) -> Result<Option<&'static str>, AppError> {
    if !kind.enabled {
        return Ok(Some("KIND_OFF"));
    }
    if view.is_own(employee) && !kind.self_service {
        return Ok(Some("NOT_ELIGIBLE"));
    }
    if let Some(audience) = &kind.audience
        && !approvals::audience::subject_admitted(&module.approvals, tx, audience, employee, today)
            .await?
    {
        return Ok(Some("NOT_ELIGIBLE"));
    }
    if !view
        .holds(tx, caller, employee, &classes_of_kind(kind), subjects)
        .await?
    {
        return Ok(Some("FIELD_RIGHTS"));
    }
    Ok(None)
}

// --- request ------------------------------------------------------------------------------------

/// The kinds the caller may request for `employee_id` (omit for yourself): switched on, for
/// oneself also self-service, the employee inside the kind's audience, and on behalf the caller
/// holds the right to every class of data the letter prints. Needs `letters.letter.request`
/// (oneself) or `letters.letter.request_on_behalf` on the employee.
pub async fn requestable(
    module: &Letters,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<RequestableKindList, AppError> {
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, employee_id).await?;
    ensure_setup(&mut tx).await?;
    let view = ClassView::of(&mut tx, caller).await?;
    let mut subjects = SubjectCache::default();
    let mut items = Vec::new();
    if employee.active {
        for kind in kinds::all(&mut tx).await? {
            if refusal(
                module,
                &mut tx,
                caller,
                &view,
                &mut subjects,
                &kind,
                employee.id,
                today,
            )
            .await?
            .is_some()
            {
                continue;
            }
            let includes = classes_of_kind(&kind).into_iter().collect();
            items.push(RequestableKind {
                code: kind.code,
                name_ar: kind.name_ar,
                name_en: kind.name_en,
                needs_addressee: kind.needs_addressee,
                needs_purpose: kind.needs_purpose,
                answer_fields: kind.answer_fields,
                includes,
            });
        }
    }
    tx.commit().await?;
    Ok(RequestableKindList { items })
}

/// Self: `letters.letter.request`; for another employee: `letters.letter.request_on_behalf` with
/// a scope covering him. The approvals permissions apply as well. `letter_type` is a kind code.
/// Refused: an inactive employee (`employee_id` INACTIVE), an unknown kind (`letter_type`
/// UNKNOWN), a kind switched off (`KIND_OFF`) or not open to this employee (`NOT_ELIGIBLE`), on
/// behalf without the right to a class of data the letter prints (403 `letter_type`
/// FIELD_RIGHTS), a built-in wording switched off (`TEMPLATE_INACTIVE`), a salary letter without a
/// contract (`employee_id` NO_CONTRACT), a bad answer (`answers.<key>` …), and for a company kind
/// a field of the wording with no value for this employee (`values.<field key>` MISSING_VALUE).
/// Audited (no addressee, purpose or answer text in the audit row).
pub async fn request(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LetterInput,
) -> Result<Letter, AppError> {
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
    let kind = kinds::find(&mut tx, &input.letter_type)
        .await?
        .ok_or_else(|| invalid("letter_type", "UNKNOWN"))?;
    let view = ClassView::of(&mut tx, caller).await?;
    let why = refusal(
        module,
        &mut tx,
        caller,
        &view,
        &mut SubjectCache::default(),
        &kind,
        employee.id,
        today,
    )
    .await?;
    match why {
        Some("FIELD_RIGHTS") => {
            return Err(AppError {
                code: ErrorCode::Forbidden,
                message: "The letter prints data you may not read for this employee.".to_owned(),
                details: vec![field_error("letter_type", "FIELD_RIGHTS")],
            });
        }
        Some(code) => return Err(invalid("letter_type", code)),
        None => {}
    }
    let mut problems = Vec::new();
    let texts = check_input(input, kind.needs_addressee, kind.needs_purpose)
        .map_err(|found| problems.extend(found))
        .ok();
    let cleaned = answers::check(&kind.answer_fields, &input.answers)
        .map_err(|found| problems.extend(found))
        .ok();
    let (Some((addressee, purpose)), Some(cleaned)) = (texts, cleaned) else {
        return Err(AppError::validation(problems));
    };
    let builtin = LetterType::from_db(&kind.code).filter(|_| kind.origin == KindOrigin::Builtin);
    if let Some(letter_type) = builtin {
        let template = templates::find(&mut tx, letter_type, input.language).await?;
        if !template.active {
            return Err(invalid("letter_type", "TEMPLATE_INACTIVE"));
        }
        if letter_type.shows_salary() {
            let facts = people::letters::letter_facts(&mut tx, employee.id, today)
                .await?
                .ok_or_else(AppError::internal)?;
            if facts.contract.is_none() {
                return Err(invalid("employee_id", "NO_CONTRACT"));
            }
        }
    } else {
        let missing = missing_now(
            &mut tx,
            &kind,
            input.language,
            employee.id,
            addressee.as_deref(),
            purpose.as_deref(),
            &cleaned,
            today,
        )
        .await?;
        if !missing.is_empty() {
            return Err(AppError::validation(
                missing
                    .iter()
                    .map(|key| field_error(format!("values.{key}"), MISSING_VALUE))
                    .collect(),
            ));
        }
    }
    let stored_answers = (!cleaned.is_empty()).then(|| json!(cleaned));
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language, addressee, purpose, \
         requested_by_membership_id, answers) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(&kind.code)
    .bind(input.language.db_value())
    .bind(addressee.as_deref())
    .bind(purpose.as_deref())
    .bind(caller.principal.membership_id)
    .bind(stored_answers)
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
            // Never the purpose, the addressee or an answer (T-0194): a decider without
            // `letters.letter.read` reads the facts too; the letter itself has them.
            facts: Some(json!({
                "letter_type": kind.code, "language": input.language.db_value(),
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
                "employee_id": employee.id, "letter_type": kind.code,
                "language": input.language, "approval_request_id": approval.id,
            })),
        },
    )
    .await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// The fields the current wording of the company kind `kind` in `language` prints that have no
/// value for `employee_id` today (rule L5). `NO_WORDING` when the kind has no wording in that
/// language.
#[allow(clippy::too_many_arguments)]
async fn missing_now(
    tx: &mut TenantTx,
    kind: &LetterKind,
    language: Language,
    employee_id: Uuid,
    addressee: Option<&str>,
    purpose: Option<&str>,
    given: &BTreeMap<String, String>,
    today: NaiveDate,
) -> Result<Vec<String>, AppError> {
    let version = kinds::current_version(tx, &kind.code, language)
        .await?
        .ok_or_else(|| invalid("language", "NO_WORDING"))?;
    let facts = people::letters::letter_facts(tx, employee_id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    let (company_ar, company_en) = crate::render::company_of(tx, facts.legal_entity_id).await?;
    let style = kind
        .date_style
        .in_force(crate::render::company_calendar(tx).await?);
    let printed = answers::printed(&kind.answer_fields, given, style, language);
    let values = crate::render::kind_values(
        &KindPrint {
            language,
            addressee,
            purpose,
            date_style: style,
            answers: &printed,
            // Any reference will do: only empty values are looked for.
            reference: "HR-00000000",
        },
        &facts,
        (&company_ar, &company_en),
        today,
    );
    let text = TemplateText {
        title: version.title,
        body: version.body,
        header: version.header,
        footer: version.footer,
    };
    Ok(crate::render::missing_values(&text, &values))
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

/// Refuses a caller who may not open `letter`: without `letters.letter.read` on its employee, or
/// (404) without the right to a class of data it prints ([`crate::classes`]).
async fn require_open(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    letter: &Letter,
) -> Result<ClassView, AppError> {
    require_on_employee(tx, caller, LETTER_READ, letter.employee_id).await?;
    let view = ClassView::of(tx, caller).await?;
    if view
        .may_open(tx, caller, letter, &mut SubjectCache::default())
        .await?
    {
        Ok(view)
    } else {
        Err(AppError::not_found())
    }
}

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
    require_open(&mut tx, caller, &letter).await?;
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
        let rows = sqlx::query(LIST_LETTERS)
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
    let view = require_open(&mut tx, caller, &letter).await?;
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

// --- issue again --------------------------------------------------------------------------------

/// Needs `letters.letter.reissue` on the letter's employee, and the caller must be allowed to open
/// the letter as in [`get`] (404 otherwise: the answer carries its texts). Only for a letter whose issue failed
/// (409 `status` NOT_FAILED otherwise): the issue job runs again with today's data and the
/// wording in force now, and the letter becomes ISSUED or stays ISSUE_FAILED with the reason. 404
/// unknown. Audited.
pub async fn reissue(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Letter, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LETTER_REISSUE).await?;
    sqlx::query("SELECT id FROM hr_letters WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock letter"))?;
    let letter = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LETTER_REISSUE, letter.employee_id).await?;
    require_open(&mut tx, caller, &letter).await?;
    let (LetterStatus::IssueFailed, Some(approval_request_id)) =
        (letter.status, letter.approval_request_id)
    else {
        return Err(conflict(
            "Only a letter whose issue failed can be issued again.",
            "status",
            "NOT_FAILED",
        ));
    };
    // The same event the approval published: the job issues a letter that is ISSUE_FAILED too.
    let job = jobs::NewJob::new(
        crate::decision::DECISION_JOB,
        json!({
            "event_type": "request.approved",
            "event": { "request_id": approval_request_id, "module": MODULE, "entity_ref": id },
        }),
    )
    .retry(jobs::Retry::UpTo(3));
    jobs::enqueue(&mut tx, job).await.map_err(|_| {
        tracing::error!(letter_id = %id, "letter issue job could not be queued");
        AppError::internal()
    })?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LETTER_REISSUED,
            entity_type: "hr_letter",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": letter.employee_id, "letter_type": letter.letter_type,
                "failure_code": letter.failure_code,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(letter)
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Letter>, AppError> {
    let row = sqlx::query(ONE_LETTER)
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
    let status = LetterStatus::from_db(&status).ok_or_else(|| decode("status"))?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let issued_on: Option<NaiveDate> = row.try_get("issued_on")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let id: Uuid = row.try_get("id")?;
    let answers: Option<serde_json::Value> = row.try_get("answers")?;
    let answers: BTreeMap<String, String> = answers
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| decode("answers"))?
        .unwrap_or_default();
    let stored_classes: Option<Vec<String>> = row.try_get("field_classes")?;
    let stored_classes = stored_classes
        .map(|codes| {
            codes
                .iter()
                .map(|code| FieldClass::from_code(code).ok_or_else(|| decode("field class")))
                .collect::<Result<BTreeSet<_>, _>>()
        })
        .transpose()?;
    // A built-in letter of a company whose kind rows are not written yet still has its name.
    let names: Option<(String, String)> = match (
        row.try_get::<Option<String>, _>("kind_name_ar")?,
        row.try_get::<Option<String>, _>("kind_name_en")?,
    ) {
        (Some(ar), Some(en)) => Some((ar, en)),
        _ => LetterType::from_db(&letter_type).map(|builtin| {
            let (ar, en) = kinds::builtin_name(builtin);
            (ar.to_owned(), en.to_owned())
        }),
    };
    let (kind_name_ar, kind_name_en) =
        names.unwrap_or_else(|| (letter_type.clone(), letter_type.clone()));
    Ok(Letter {
        id,
        reference: reference(id),
        employee_id: row.try_get("employee_id")?,
        letter_type,
        kind_name_ar,
        kind_name_en,
        language: Language::from_db(&language).ok_or_else(|| decode("language"))?,
        addressee: row.try_get("addressee")?,
        purpose: row.try_get("purpose")?,
        answers,
        status,
        approval_request_id: row.try_get("approval_request_id")?,
        template_version_no: row.try_get("template_version_no")?,
        letter_number: row.try_get("letter_number")?,
        pdf_available: status == LetterStatus::Issued,
        failure_code: row.try_get("failure_code")?,
        issued_on: issued_on.map(CivilDate::from_naive),
        issued_at: at("issued_at")?,
        decided_at: at("decided_at")?,
        revoked_at: at("revoked_at")?,
        created_at: Timestamp::from_datetime(created),
        stored_classes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> LetterInput {
        LetterInput {
            employee_id: None,
            letter_type: "EXPERIENCE".to_owned(),
            language: Language::Ar,
            addressee: None,
            purpose: None,
            answers: BTreeMap::new(),
        }
    }

    fn codes(problems: Vec<kernel::FieldError>) -> Vec<(String, String)> {
        problems.into_iter().map(|d| (d.field, d.code)).collect()
    }

    #[test]
    fn required_inputs_follow_the_kind() {
        assert_eq!(check_input(&input(), false, false).unwrap(), (None, None));
        assert_eq!(
            codes(check_input(&input(), true, false).unwrap_err()),
            vec![("addressee".to_owned(), "REQUIRED".to_owned())]
        );
        let mut blank = input();
        blank.purpose = Some("   ".to_owned());
        assert_eq!(
            codes(check_input(&blank, false, true).unwrap_err()),
            vec![("purpose".to_owned(), "REQUIRED".to_owned())]
        );
        let mut long = input();
        long.addressee = Some("x".repeat(MAX_ADDRESSEE + 1));
        long.purpose = Some("y".repeat(MAX_PURPOSE + 1));
        assert_eq!(
            codes(check_input(&long, false, false).unwrap_err()),
            vec![
                ("addressee".to_owned(), "TOO_LONG".to_owned()),
                ("purpose".to_owned(), "TOO_LONG".to_owned()),
            ]
        );
        let mut trimmed = input();
        trimmed.addressee = Some("  France ".to_owned());
        assert_eq!(
            check_input(&trimmed, true, false).unwrap(),
            (Some("France".to_owned()), None)
        );
    }

    #[test]
    fn a_request_reads_a_kind_code_and_optional_answers() {
        let plain: LetterInput =
            serde_json::from_value(json!({ "letter_type": "NOC", "language": "AR" })).unwrap();
        assert_eq!(plain.letter_type, "NOC");
        assert!(plain.answers.is_empty());
        let own: LetterInput = serde_json::from_value(json!({
            "letter_type": "co_training", "language": "EN", "answers": { "course": "Rust" },
        }))
        .unwrap();
        assert_eq!(own.answers.get("course").map(String::as_str), Some("Rust"));
    }

    #[test]
    fn statuses_round_trip() {
        for status in [
            LetterStatus::Pending,
            LetterStatus::Issued,
            LetterStatus::Rejected,
            LetterStatus::Cancelled,
            LetterStatus::Revoked,
            LetterStatus::IssueFailed,
        ] {
            assert_eq!(LetterStatus::from_db(status.db_value()), Some(status));
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                json!(status.db_value())
            );
        }
    }
}
