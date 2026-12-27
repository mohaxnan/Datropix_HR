//! Letter kinds and the versions of their wording (card T-0176 S1, migration 0123; rules L1, L2,
//! L9).
//!
//! A kind is one of the five built-in letters or the company's own (`co_<slug>`): names, on / off,
//! self-service, who may ask (the approvals [`Audience`]), up to five questions asked with the
//! request, the date style. A kind is never deleted: off = no new requests.
//!
//! Every save of a wording (kind × language) writes a NEW immutable version; the current wording
//! is the highest `version_no`. The built-in letters keep their head row in `letter_templates`
//! (they are requested and issued exactly as before): their kind row and version 1 of their present
//! wording are written the first time the module runs ([`ensure_builtin`]), and every later save
//! through `templates::update` adds a version. The wording of a company kind lives in the versions
//! only.
//!
//! Requests of company kinds, the version stored on an issued letter and numbering: T-0176 S2.

use access::Caller;
use approvals::audience::Audience;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, FieldError, Timestamp};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::catalog::{self, DateStyle, PlaceholderClass};
use crate::templates::{MAX_BODY, MAX_TITLE, TEMPLATE_UPDATED};
use crate::{
    Language, LetterType, Letters, TEMPLATE_MANAGE, TEMPLATE_READ, conflict, ensure_setup,
    field_error, query_failed,
};

pub const KIND_CREATED: Action = Action::new("letters.kind.create");
pub const KIND_UPDATED: Action = Action::new("letters.kind.update");
pub const MAX_NAME: usize = 120;
/// Header and footer of a wording, each.
pub const MAX_EDGE_TEXT: usize = 500;
pub const MAX_ANSWER_FIELDS: usize = 5;
pub const MAX_OPTIONS: usize = 20;
pub const MAX_LABEL: usize = 120;
pub const MAX_OPTION: usize = 100;
/// Prefix of a company kind's code: a later built-in code never starts with it.
pub const COMPANY_PREFIX: &str = "co_";

/// Where a kind comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum KindOrigin {
    /// One of the five letters every company has.
    Builtin,
    /// Written by the company.
    Company,
}

/// The type of a request question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AnswerType {
    /// Free text, at most 200 characters.
    Text,
    Date,
    /// One of `options`.
    Choice,
}

/// A question asked with the request of a kind; its answer prints as `{{request.<key>}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AnswerField {
    /// `^[a-z][a-z0-9_]{0,30}$`, unique in the kind.
    pub key: String,
    /// 1–120 characters.
    pub label_ar: String,
    /// 1–120 characters.
    pub label_en: String,
    #[serde(rename = "type")]
    pub answer_type: AnswerType,
    /// For CHOICE: 1–20 options of 1–100 characters; empty otherwise.
    #[serde(default)]
    pub options: Vec<String>,
    pub required: bool,
}

/// The current version number of a kind's wording per language (`null` = no wording yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct KindVersions {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ar: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub en: Option<i32>,
}

/// A letter kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterKind {
    /// A built-in code (`SALARY_CERTIFICATE` …) or `co_<slug>`.
    pub code: String,
    pub origin: KindOrigin,
    pub name_ar: String,
    pub name_en: String,
    /// Off = no new requests; a waiting request is still decided and issued.
    pub enabled: bool,
    /// An employee may ask for it himself.
    pub self_service: bool,
    /// Who may ask; `null` = everyone.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub audience: Option<Audience>,
    pub needs_addressee: bool,
    pub needs_purpose: bool,
    pub answer_fields: Vec<AnswerField>,
    pub date_style: DateStyle,
    /// The classes of the fields the current wording prints (both languages). `PAY`, `ID` and
    /// `PERSONAL` limit who besides the employee may open the letter.
    pub field_classes: Vec<PlaceholderClass>,
    pub versions: KindVersions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterKindList {
    pub items: Vec<LetterKind>,
}

/// The wording of a kind in one language: plain text with `{{placeholders}}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TemplateText {
    /// 1–200 characters.
    pub title: String,
    /// 1–8000 characters; paragraphs separated by blank lines.
    pub body: String,
    /// At most 500 characters, printed above the title; may be empty.
    #[serde(default)]
    pub header: String,
    /// At most 500 characters, printed under the signature line; may be empty.
    #[serde(default)]
    pub footer: String,
}

/// The first wording of a new kind, both languages.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct KindTemplates {
    pub ar: TemplateText,
    pub en: TemplateText,
}

/// A new company kind with version 1 of its wording.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LetterKindInput {
    /// `^co_[a-z0-9_]{1,27}$`.
    pub code: String,
    /// 1–120 characters.
    pub name_ar: String,
    /// 1–120 characters.
    pub name_en: String,
    pub self_service: bool,
    /// Who may ask; omit or `null` for everyone.
    #[serde(default)]
    pub audience: Option<Audience>,
    pub needs_addressee: bool,
    pub needs_purpose: bool,
    /// At most 5.
    pub answer_fields: Vec<AnswerField>,
    pub date_style: DateStyle,
    pub templates: KindTemplates,
}

/// Only the fields sent change. `audience: null` = everyone.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LetterKindPatch {
    /// Company kinds only (a built-in kind keeps its name: `BUILTIN`).
    pub name_ar: Option<String>,
    /// Company kinds only.
    pub name_en: Option<String>,
    pub enabled: Option<bool>,
    pub self_service: Option<bool>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Audience>))]
    #[serde(default, deserialize_with = "present")]
    pub audience: Option<Option<Audience>>,
    pub needs_addressee: Option<bool>,
    pub needs_purpose: Option<bool>,
    /// Removing a question the current wording still prints is refused (`IN_USE`).
    pub answer_fields: Option<Vec<AnswerField>>,
    pub date_style: Option<DateStyle>,
}

/// A field sent as `null` is `Some(None)`; a field not sent stays `None` (serde default).
fn present<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// One saved wording of a kind in a language. Never changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterTemplateVersion {
    pub id: Uuid,
    pub kind_code: String,
    pub language: Language,
    /// 1, 2, 3 … per kind and language; the highest is the current wording.
    pub version_no: i32,
    pub title: String,
    pub body: String,
    pub header: String,
    pub footer: String,
    /// `null` = written by the system (version 1 of a built-in letter).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub saved_by_membership_id: Option<Uuid>,
    pub saved_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterTemplateVersionList {
    /// Newest first.
    pub items: Vec<LetterTemplateVersion>,
}

// --- validation ---------------------------------------------------------------------------------

/// Is `code` a company kind code (`^co_[a-z0-9_]{1,27}$`)?
pub fn is_company_code(code: &str) -> bool {
    code.strip_prefix(COMPANY_PREFIX).is_some_and(|slug| {
        (1..=27).contains(&slug.len())
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    })
}

/// Is `key` an answer key (`^[a-z][a-z0-9_]{0,30}$`)?
pub fn is_answer_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && key.len() <= 31
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn within(text: &str, max: usize) -> bool {
    let chars = text.trim().chars().count();
    (1..=max).contains(&chars)
}

/// The field errors of a kind's questions (`answer_fields` TOO_MANY, `answer_fields[i].<part>`
/// INVALID / DUPLICATE).
pub fn answer_field_problems(fields: &[AnswerField]) -> Vec<FieldError> {
    let mut problems = Vec::new();
    if fields.len() > MAX_ANSWER_FIELDS {
        problems.push(field_error("answer_fields", "TOO_MANY"));
    }
    for (i, question) in fields.iter().enumerate() {
        let at = |part: &str| format!("answer_fields[{i}].{part}");
        if !is_answer_key(&question.key) {
            problems.push(field_error(at("key"), "INVALID"));
        } else if fields[..i].iter().any(|other| other.key == question.key) {
            problems.push(field_error(at("key"), "DUPLICATE"));
        }
        if !within(&question.label_ar, MAX_LABEL) {
            problems.push(field_error(at("label_ar"), "INVALID"));
        }
        if !within(&question.label_en, MAX_LABEL) {
            problems.push(field_error(at("label_en"), "INVALID"));
        }
        let options_fit = match question.answer_type {
            AnswerType::Choice => {
                (1..=MAX_OPTIONS).contains(&question.options.len())
                    && question
                        .options
                        .iter()
                        .all(|option| within(option, MAX_OPTION))
            }
            AnswerType::Text | AnswerType::Date => question.options.is_empty(),
        };
        if !options_fit {
            problems.push(field_error(at("options"), "INVALID"));
        }
    }
    problems
}

/// The field errors of one wording, with `prefix` before each field name (`templates.ar.`).
pub fn text_problems(prefix: &str, text: &TemplateText, answer_keys: &[&str]) -> Vec<FieldError> {
    let mut problems = Vec::new();
    let at = |part: &str| format!("{prefix}{part}");
    if !within(&text.title, MAX_TITLE) {
        problems.push(field_error(at("title"), "OUT_OF_RANGE"));
    }
    if !within(&text.body, MAX_BODY) {
        problems.push(field_error(at("body"), "OUT_OF_RANGE"));
    }
    for (name, edge) in [("header", &text.header), ("footer", &text.footer)] {
        if edge.trim().chars().count() > MAX_EDGE_TEXT {
            problems.push(field_error(at(name), "OUT_OF_RANGE"));
        }
    }
    let parts = [
        ("title", text.title.as_str()),
        ("body", text.body.as_str()),
        ("header", text.header.as_str()),
        ("footer", text.footer.as_str()),
    ];
    for problem in catalog::check_texts(&parts, answer_keys) {
        problems.push(field_error(at(&problem.field), &problem.code));
    }
    problems
}

fn answer_keys(fields: &[AnswerField]) -> Vec<&str> {
    fields
        .iter()
        .map(|question| question.key.as_str())
        .collect()
}

fn audience_problems(audience: Option<&Audience>) -> Vec<FieldError> {
    match audience.map(Audience::validate) {
        Some(Err(error)) => error
            .details
            .into_iter()
            .map(|detail| field_error(format!("audience.{}", detail.field), &detail.code))
            .collect(),
        _ => Vec::new(),
    }
}

/// The role codes of `audience` that are not roles of this company (`audience.role_codes[i]`
/// UNKNOWN): a kind limited to a role nobody can hold could never be requested.
async fn unknown_roles(
    tx: &mut TenantTx,
    audience: Option<&Audience>,
) -> Result<Vec<FieldError>, AppError> {
    let mut problems = Vec::new();
    for (i, code) in audience
        .map(|audience| audience.role_codes.as_slice())
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        if access::roles::find_role(tx, code).await?.is_none() {
            problems.push(field_error(format!("audience.role_codes[{i}]"), "UNKNOWN"));
        }
    }
    Ok(problems)
}

/// `None` for "everyone" (no rule and no list), so the column stays NULL.
fn stored_audience(audience: Option<&Audience>) -> Result<Option<Value>, AppError> {
    match audience {
        Some(audience) if !audience.is_everyone() => serde_json::to_value(audience)
            .map(Some)
            .map_err(|_| AppError::internal()),
        _ => Ok(None),
    }
}

// --- built-in kinds -----------------------------------------------------------------------------

/// The (Arabic, English) name of a built-in kind.
pub const fn builtin_name(letter_type: LetterType) -> (&'static str, &'static str) {
    match letter_type {
        LetterType::SalaryCertificate => ("تعريف بالراتب", "Salary certificate"),
        LetterType::Experience => ("شهادة خبرة", "Experience certificate"),
        LetterType::Noc => ("خطاب عدم ممانعة", "No-objection letter"),
        LetterType::Embassy => ("خطاب إلى سفارة", "Letter to an embassy"),
        LetterType::SalaryTransfer => ("خطاب تحويل راتب", "Salary transfer letter"),
    }
}

/// Writes the five built-in kinds the company does not have yet and version 1 of every built-in
/// wording that has no version (the text in `letter_templates` as it is now, unchanged). Runs after
/// `templates::ensure_defaults`; concurrent first uses are safe (ON CONFLICT). The built-in kinds
/// print dates as before (`GREGORIAN`).
pub(crate) async fn ensure_builtin(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    for letter_type in LetterType::ALL {
        let (name_ar, name_en) = builtin_name(letter_type);
        sqlx::query(
            "INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en, needs_addressee, needs_purpose, \
             date_style) VALUES ($1, $2, 'BUILTIN', $3, $4, $5, $6, 'GREGORIAN') \
             ON CONFLICT (tenant_id, code) DO NOTHING",
        )
        .bind(tenant)
        .bind(letter_type.db_value())
        .bind(name_ar)
        .bind(name_en)
        .bind(letter_type.needs_addressee())
        .bind(letter_type.needs_purpose())
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed letter kind"))?;
    }
    sqlx::query(
        "INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body) \
         SELECT t.tenant_id, t.letter_type, t.language, 1, t.title, t.body FROM letter_templates t \
         WHERE t.tenant_id = $1 AND NOT EXISTS ( \
             SELECT 1 FROM letter_template_versions v \
             WHERE v.tenant_id = t.tenant_id AND v.kind_code = t.letter_type AND v.language = t.language) \
         ON CONFLICT (tenant_id, kind_code, language, version_no) DO NOTHING",
    )
    .bind(tenant)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("seed letter template versions"))?;
    Ok(())
}

// --- rows ---------------------------------------------------------------------------------------

macro_rules! kind_select {
    ($filter:literal) => {
        concat!(
            "SELECT k.code, k.origin, k.name_ar, k.name_en, k.enabled, k.self_service, k.audience, \
                    k.needs_addressee, k.needs_purpose, k.answer_fields, k.date_style, \
                    (SELECT max(v.version_no) FROM letter_template_versions v WHERE v.tenant_id = k.tenant_id \
                        AND v.kind_code = k.code AND v.language = 'AR') AS version_ar, \
                    (SELECT max(v.version_no) FROM letter_template_versions v WHERE v.tenant_id = k.tenant_id \
                        AND v.kind_code = k.code AND v.language = 'EN') AS version_en, \
                    (SELECT string_agg(concat_ws(E'\\n', v.header, v.title, v.body, v.footer), E'\\n') \
                     FROM letter_template_versions v WHERE v.tenant_id = k.tenant_id AND v.kind_code = k.code \
                        AND v.version_no = (SELECT max(m.version_no) FROM letter_template_versions m \
                            WHERE m.tenant_id = v.tenant_id AND m.kind_code = v.kind_code \
                              AND m.language = v.language)) AS current_text \
             FROM letter_kinds k WHERE k.tenant_id = $1",
            $filter
        )
    };
}

const LIST_KINDS: &str = kind_select!(" ORDER BY k.origin, k.code");
const ONE_KIND: &str = kind_select!(" AND k.code = $2");
const ONE_KIND_LOCKED: &str = "SELECT origin, answer_fields FROM letter_kinds WHERE tenant_id = $1 AND code = $2 \
                               FOR UPDATE";

macro_rules! version_columns {
    () => {
        "id, kind_code, language, version_no, title, body, header, footer, saved_by_membership_id, saved_at"
    };
}

fn to_kind(row: &PgRow) -> Result<LetterKind, sqlx::Error> {
    let unknown = |what: &'static str| sqlx::Error::Decode(what.into());
    let code: String = row.try_get("code")?;
    let origin = match row.try_get::<String, _>("origin")?.as_str() {
        "BUILTIN" => KindOrigin::Builtin,
        "COMPANY" => KindOrigin::Company,
        _ => return Err(unknown("unknown letter kind origin")),
    };
    let audience: Option<Value> = row.try_get("audience")?;
    let audience = audience
        .map(serde_json::from_value::<Audience>)
        .transpose()
        .map_err(|_| unknown("letter kind audience"))?;
    let answer_fields: Value = row.try_get("answer_fields")?;
    let answer_fields: Vec<AnswerField> =
        serde_json::from_value(answer_fields).map_err(|_| unknown("letter kind questions"))?;
    let date_style: String = row.try_get("date_style")?;
    let current_text: Option<String> = row.try_get("current_text")?;
    let mut classes = catalog::classes_in(current_text.as_deref().unwrap_or_default());
    // A built-in salary letter prints pay whatever its present wording says (as `classes`).
    if LetterType::from_db(&code).is_some_and(LetterType::shows_salary) {
        classes.insert(PlaceholderClass::Pay);
    }
    Ok(LetterKind {
        code,
        origin,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        enabled: row.try_get("enabled")?,
        self_service: row.try_get("self_service")?,
        audience,
        needs_addressee: row.try_get("needs_addressee")?,
        needs_purpose: row.try_get("needs_purpose")?,
        answer_fields,
        date_style: DateStyle::from_db(&date_style)
            .ok_or_else(|| unknown("unknown letter date style"))?,
        field_classes: classes.into_iter().collect(),
        versions: KindVersions {
            ar: row.try_get("version_ar")?,
            en: row.try_get("version_en")?,
        },
    })
}

fn to_version(row: &PgRow) -> Result<LetterTemplateVersion, sqlx::Error> {
    let language: String = row.try_get("language")?;
    let saved_at: DateTime<Utc> = row.try_get("saved_at")?;
    Ok(LetterTemplateVersion {
        id: row.try_get("id")?,
        kind_code: row.try_get("kind_code")?,
        language: Language::from_db(&language)
            .ok_or_else(|| sqlx::Error::Decode("unknown language".into()))?,
        version_no: row.try_get("version_no")?,
        title: row.try_get("title")?,
        body: row.try_get("body")?,
        header: row.try_get("header")?,
        footer: row.try_get("footer")?,
        saved_by_membership_id: row.try_get("saved_by_membership_id")?,
        saved_at: Timestamp::from_datetime(saved_at),
    })
}

/// The kind `code` of this company (`None` = no such kind here).
pub(crate) async fn find(tx: &mut TenantTx, code: &str) -> Result<Option<LetterKind>, AppError> {
    let row = sqlx::query(ONE_KIND)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find letter kind"))?;
    row.as_ref()
        .map(to_kind)
        .transpose()
        .map_err(query_failed("decode letter kind"))
}

/// Every kind of this company: the built-in ones first, then the company's own.
pub(crate) async fn all(tx: &mut TenantTx) -> Result<Vec<LetterKind>, AppError> {
    let rows = sqlx::query(LIST_KINDS)
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("list letter kinds"))?;
    rows.iter()
        .map(to_kind)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode letter kind"))
}

/// Inserts the next version of a kind's wording in a language. The caller holds the kind's row
/// lock (or has just created the kind), so two saves never take the same number.
pub(crate) async fn record_version(
    tx: &mut TenantTx,
    code: &str,
    language: Language,
    text: &TemplateText,
    saved_by: Option<Uuid>,
) -> Result<LetterTemplateVersion, AppError> {
    let row = sqlx::query(concat!(
        "INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body, header, \
         footer, saved_by_membership_id) \
         SELECT $1, $2, $3, COALESCE(max(version_no), 0) + 1, $4, $5, $6, $7, $8 FROM letter_template_versions \
         WHERE tenant_id = $1 AND kind_code = $2 AND language = $3 RETURNING ",
        version_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(language.db_value())
    .bind(text.title.trim())
    .bind(text.body.trim())
    .bind(text.header.trim())
    .bind(text.footer.trim())
    .bind(saved_by)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert letter template version"))?;
    to_version(&row).map_err(query_failed("decode letter template version"))
}

/// Locks the kind's row: (origin, questions), `None` = no such kind in this company.
async fn lock_kind(
    tx: &mut TenantTx,
    code: &str,
) -> Result<Option<(KindOrigin, Vec<AnswerField>)>, AppError> {
    let row = sqlx::query(ONE_KIND_LOCKED)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("lock letter kind"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let decode = || -> Result<(KindOrigin, Vec<AnswerField>), sqlx::Error> {
        let origin = match row.try_get::<String, _>("origin")?.as_str() {
            "BUILTIN" => KindOrigin::Builtin,
            _ => KindOrigin::Company,
        };
        let fields: Value = row.try_get("answer_fields")?;
        let fields = serde_json::from_value(fields)
            .map_err(|_| sqlx::Error::Decode("letter kind questions".into()))?;
        Ok((origin, fields))
    };
    decode()
        .map(Some)
        .map_err(query_failed("decode letter kind"))
}

/// The current wording of a kind in a language (`None` = none saved yet).
pub(crate) async fn current_version(
    tx: &mut TenantTx,
    code: &str,
    language: Language,
) -> Result<Option<LetterTemplateVersion>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        version_columns!(),
        " FROM letter_template_versions WHERE tenant_id = $1 AND kind_code = $2 AND language = $3 \
         ORDER BY version_no DESC LIMIT 1"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(language.db_value())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read letter template version"))?;
    row.as_ref()
        .map(to_version)
        .transpose()
        .map_err(query_failed("decode letter template version"))
}

// --- services -----------------------------------------------------------------------------------

/// Needs `letters.template.read` (company-wide). The built-in kinds first, then the company's own.
pub async fn list(module: &Letters, caller: &Caller<'_>) -> Result<LetterKindList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_READ).await?;
    ensure_setup(&mut tx).await?;
    let items = all(&mut tx).await?;
    tx.commit().await?;
    Ok(LetterKindList { items })
}

/// Needs `letters.template.manage` (company-wide). Creates a company kind with version 1 of both
/// wordings. 409 `code` DUPLICATE; 422 `code` INVALID, names OUT_OF_RANGE, `answer_fields…`,
/// `audience.…`, `templates.<ar|en>.<part>` OUT_OF_RANGE / UNKNOWN_PLACEHOLDER. Audited (no text).
pub async fn create(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LetterKindInput,
) -> Result<LetterKind, AppError> {
    let mut problems = Vec::new();
    if !is_company_code(&input.code) {
        problems.push(field_error("code", "INVALID"));
    }
    for (field, name) in [("name_ar", &input.name_ar), ("name_en", &input.name_en)] {
        if !within(name, MAX_NAME) {
            problems.push(field_error(field, "OUT_OF_RANGE"));
        }
    }
    problems.extend(answer_field_problems(&input.answer_fields));
    problems.extend(audience_problems(input.audience.as_ref()));
    let keys = answer_keys(&input.answer_fields);
    problems.extend(text_problems("templates.ar.", &input.templates.ar, &keys));
    problems.extend(text_problems("templates.en.", &input.templates.en, &keys));
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let audience = stored_audience(input.audience.as_ref())?;
    let questions = serde_json::to_value(&input.answer_fields).map_err(|_| AppError::internal())?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let unknown = unknown_roles(&mut tx, input.audience.as_ref()).await?;
    if !unknown.is_empty() {
        return Err(AppError::validation(unknown));
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en, self_service, audience, \
         needs_addressee, needs_purpose, answer_fields, date_style) \
         VALUES ($1, $2, 'COMPANY', $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT (tenant_id, code) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(input.self_service)
    .bind(&audience)
    .bind(input.needs_addressee)
    .bind(input.needs_purpose)
    .bind(&questions)
    .bind(input.date_style.db_value())
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert letter kind"))?;
    let Some(id) = id else {
        return Err(conflict(
            "a letter kind with this code exists",
            "code",
            "DUPLICATE",
        ));
    };
    let saved_by = Some(caller.principal.membership_id);
    record_version(
        &mut tx,
        &input.code,
        Language::Ar,
        &input.templates.ar,
        saved_by,
    )
    .await?;
    record_version(
        &mut tx,
        &input.code,
        Language::En,
        &input.templates.en,
        saved_by,
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: KIND_CREATED,
            entity_type: "letter_kind",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "code": input.code, "self_service": input.self_service,
                "restricted_audience": audience.is_some(),
                "needs_addressee": input.needs_addressee, "needs_purpose": input.needs_purpose,
                "answer_keys": keys, "date_style": input.date_style, "version_no": 1,
            })),
        },
    )
    .await?;
    let kind = find(&mut tx, &input.code)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(kind)
}

/// Needs `letters.template.manage` (company-wide). 404 unknown kind; 422 `name_ar` / `name_en`
/// BUILTIN for a built-in kind, `answer_fields` IN_USE when the current wording still prints a
/// removed question, and the field errors of [`create`]. Audited (the changed field names).
pub async fn update(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    patch: &LetterKindPatch,
) -> Result<LetterKind, AppError> {
    let mut problems = Vec::new();
    for (field, name) in [("name_ar", &patch.name_ar), ("name_en", &patch.name_en)] {
        if name.as_ref().is_some_and(|name| !within(name, MAX_NAME)) {
            problems.push(field_error(field, "OUT_OF_RANGE"));
        }
    }
    if let Some(fields) = &patch.answer_fields {
        problems.extend(answer_field_problems(fields));
    }
    if let Some(audience) = &patch.audience {
        problems.extend(audience_problems(audience.as_ref()));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let (origin, _) = lock_kind(&mut tx, code)
        .await?
        .ok_or_else(AppError::not_found)?;
    if let Some(audience) = &patch.audience {
        let unknown = unknown_roles(&mut tx, audience.as_ref()).await?;
        if !unknown.is_empty() {
            return Err(AppError::validation(unknown));
        }
    }
    let before = find(&mut tx, code).await?.ok_or_else(AppError::internal)?;
    if origin == KindOrigin::Builtin {
        // A built-in letter keeps its names, and what its fixed layout does not read: it prints
        // Gregorian dates and has no request questions. Everything else in the patch (on / off,
        // self-service, who may ask, addressee / purpose asked) is enforced when it is requested.
        let fixed: Vec<FieldError> = [
            ("name_ar", patch.name_ar.is_some()),
            ("name_en", patch.name_en.is_some()),
            ("answer_fields", patch.answer_fields.is_some()),
            ("date_style", patch.date_style.is_some()),
        ]
        .into_iter()
        .filter(|(_, sent)| *sent)
        .map(|(field, _)| field_error(field, "BUILTIN"))
        .collect();
        if !fixed.is_empty() {
            return Err(AppError::validation(fixed));
        }
    }
    if let Some(fields) = &patch.answer_fields {
        let kept = answer_keys(fields);
        let mut printed = std::collections::BTreeSet::new();
        for language in Language::ALL {
            if let Some(version) = current_version(&mut tx, code, language).await? {
                for part in [
                    &version.header,
                    &version.title,
                    &version.body,
                    &version.footer,
                ] {
                    printed.extend(catalog::answers_in(part));
                }
            }
        }
        if printed.iter().any(|key| !kept.contains(&key.as_str())) {
            return Err(AppError::validation(vec![field_error(
                "answer_fields",
                "IN_USE",
            )]));
        }
    }
    let audience = match &patch.audience {
        Some(audience) => stored_audience(audience.as_ref())?,
        None => stored_audience(before.audience.as_ref())?,
    };
    let fields = patch
        .answer_fields
        .as_ref()
        .unwrap_or(&before.answer_fields);
    let questions = serde_json::to_value(fields).map_err(|_| AppError::internal())?;
    let name_ar = patch
        .name_ar
        .as_deref()
        .map_or(before.name_ar.as_str(), str::trim);
    let name_en = patch
        .name_en
        .as_deref()
        .map_or(before.name_en.as_str(), str::trim);
    let id: Uuid = sqlx::query_scalar(
        "UPDATE letter_kinds SET name_ar = $3, name_en = $4, enabled = $5, self_service = $6, audience = $7, \
         needs_addressee = $8, needs_purpose = $9, answer_fields = $10, date_style = $11 \
         WHERE tenant_id = $1 AND code = $2 RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(name_ar)
    .bind(name_en)
    .bind(patch.enabled.unwrap_or(before.enabled))
    .bind(patch.self_service.unwrap_or(before.self_service))
    .bind(&audience)
    .bind(patch.needs_addressee.unwrap_or(before.needs_addressee))
    .bind(patch.needs_purpose.unwrap_or(before.needs_purpose))
    .bind(&questions)
    .bind(patch.date_style.unwrap_or(before.date_style).db_value())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("update letter kind"))?;
    let after = find(&mut tx, code).await?.ok_or_else(AppError::internal)?;
    let state = |kind: &LetterKind| {
        json!({
            "code": kind.code, "enabled": kind.enabled, "self_service": kind.self_service,
            "restricted_audience": kind.audience.is_some(),
            "needs_addressee": kind.needs_addressee, "needs_purpose": kind.needs_purpose,
            "answer_keys": answer_keys(&kind.answer_fields), "date_style": kind.date_style,
        })
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: KIND_UPDATED,
            entity_type: "letter_kind",
            entity_id: Some(id),
            before: Some(state(&before)),
            after: Some(state(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `letters.template.manage` (company-wide). Saves a new version of a COMPANY kind's wording
/// in a language. 404 unknown kind; 409 `code` BUILTIN (a built-in letter is edited through
/// `PUT /v1/letters/templates/{letter_type}/{language}` until its requests move to versions, S2);
/// 422 as [`text_problems`]. Audited with the version number (lengths only, no text).
pub async fn save_version(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    language: Language,
    text: &TemplateText,
) -> Result<LetterTemplateVersion, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let (origin, fields) = lock_kind(&mut tx, code)
        .await?
        .ok_or_else(AppError::not_found)?;
    if origin == KindOrigin::Builtin {
        return Err(conflict(
            "a built-in letter is edited through its template",
            "code",
            "BUILTIN",
        ));
    }
    let problems = text_problems("", text, &answer_keys(&fields));
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let version = record_version(
        &mut tx,
        code,
        language,
        text,
        Some(caller.principal.membership_id),
    )
    .await?;
    audit_version(&mut tx, caller, meta, &version).await?;
    tx.commit().await?;
    Ok(version)
}

/// The audit row of a saved version: kind, language, number and lengths; never the text.
pub(crate) async fn audit_version(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    version: &LetterTemplateVersion,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TEMPLATE_UPDATED,
            entity_type: "letter_template_version",
            entity_id: Some(version.id),
            before: None,
            after: Some(json!({
                "kind_code": version.kind_code, "language": version.language,
                "version_no": version.version_no,
                "title_chars": version.title.chars().count(),
                "body_chars": version.body.chars().count(),
                "header_chars": version.header.chars().count(),
                "footer_chars": version.footer.chars().count(),
            })),
        },
    )
    .await?;
    Ok(())
}

/// Needs `letters.template.read` (company-wide). Every version of a kind's wording in a language,
/// newest first. 404 unknown kind.
pub async fn versions(
    module: &Letters,
    caller: &Caller<'_>,
    code: &str,
    language: Language,
) -> Result<LetterTemplateVersionList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_READ).await?;
    ensure_setup(&mut tx).await?;
    if find(&mut tx, code).await?.is_none() {
        return Err(AppError::not_found());
    }
    let rows = sqlx::query(concat!(
        "SELECT ",
        version_columns!(),
        " FROM letter_template_versions WHERE tenant_id = $1 AND kind_code = $2 AND language = $3 \
         ORDER BY version_no DESC"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(language.db_value())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list letter template versions"))?;
    let items = rows
        .iter()
        .map(to_version)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode letter template version"))?;
    tx.commit().await?;
    Ok(LetterTemplateVersionList { items })
}

/// The next version of a built-in letter's wording, written by `templates::update` in its own
/// transaction (the kind's row is locked first). Returns the version number.
pub(crate) async fn record_builtin_version(
    tx: &mut TenantTx,
    letter_type: LetterType,
    language: Language,
    (title, body): (&str, &str),
    saved_by: Uuid,
) -> Result<i32, AppError> {
    lock_kind(tx, letter_type.db_value())
        .await?
        .ok_or_else(AppError::internal)?;
    let text = TemplateText {
        title: title.to_owned(),
        body: body.to_owned(),
        header: String::new(),
        footer: String::new(),
    };
    let version =
        record_version(tx, letter_type.db_value(), language, &text, Some(saved_by)).await?;
    Ok(version.version_no)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(key: &str, answer_type: AnswerType, options: &[&str]) -> AnswerField {
        AnswerField {
            key: key.to_owned(),
            label_ar: "سؤال".to_owned(),
            label_en: "Question".to_owned(),
            answer_type,
            options: options.iter().map(|o| (*o).to_owned()).collect(),
            required: true,
        }
    }

    #[test]
    fn company_codes_never_collide_with_built_in_ones() {
        for code in [
            "co_training",
            "co_a",
            "co_1_2",
            "co_abcdefghijklmnopqrstuvwxyz0",
        ] {
            assert!(is_company_code(code), "{code}");
        }
        for code in [
            "co_",
            "training",
            "CO_training",
            "co_Training",
            "co_a-b",
            "co_abcdefghijklmnopqrstuvwxyz01",
            "co_ا",
            "",
        ] {
            assert!(!is_company_code(code), "{code}");
        }
        for letter_type in LetterType::ALL {
            assert!(!is_company_code(letter_type.db_value()));
            let (ar, en) = builtin_name(letter_type);
            assert!(within(ar, MAX_NAME) && within(en, MAX_NAME));
        }
    }

    #[test]
    fn questions_are_checked() {
        assert!(is_answer_key("course") && is_answer_key("a") && is_answer_key("a_1"));
        for key in ["", "1a", "A", "a-b", "_a", &"a".repeat(32)] {
            assert!(!is_answer_key(key), "{key}");
        }
        let good = vec![
            question("course", AnswerType::Text, &[]),
            question("city", AnswerType::Choice, &["Riyadh", "Jeddah"]),
            question("day", AnswerType::Date, &[]),
        ];
        assert!(answer_field_problems(&good).is_empty());
        let bad = vec![
            question("course", AnswerType::Text, &["x"]),
            question("course", AnswerType::Choice, &[]),
            question("Bad", AnswerType::Date, &[]),
        ];
        let problems: Vec<(String, String)> = answer_field_problems(&bad)
            .into_iter()
            .map(|p| (p.field, p.code))
            .collect();
        assert_eq!(
            problems,
            vec![
                ("answer_fields[0].options".to_owned(), "INVALID".to_owned()),
                ("answer_fields[1].key".to_owned(), "DUPLICATE".to_owned()),
                ("answer_fields[1].options".to_owned(), "INVALID".to_owned()),
                ("answer_fields[2].key".to_owned(), "INVALID".to_owned()),
            ]
        );
        let many: Vec<AnswerField> = (0..6)
            .map(|i| question(&format!("q{i}"), AnswerType::Text, &[]))
            .collect();
        assert_eq!(answer_field_problems(&many)[0].code, "TOO_MANY");
    }

    #[test]
    fn a_wording_is_checked_against_the_catalog_and_the_kinds_questions() {
        let text = |body: &str, footer: &str| TemplateText {
            title: "Training letter".to_owned(),
            body: body.to_owned(),
            header: String::new(),
            footer: footer.to_owned(),
        };
        assert!(
            text_problems(
                "",
                &text(
                    "{{employee.name}} {{request.course}} {{letter.date.hijri}}",
                    ""
                ),
                &["course"]
            )
            .is_empty()
        );
        let problems = text_problems(
            "templates.ar.",
            &text("{{employee.iban}}", "{{request.other}}"),
            &["course"],
        );
        let fields: Vec<&str> = problems.iter().map(|p| p.field.as_str()).collect();
        assert_eq!(fields, vec!["templates.ar.body", "templates.ar.footer"]);
        assert!(problems.iter().all(|p| p.code == "UNKNOWN_PLACEHOLDER"));
        let long = text(&"x".repeat(MAX_BODY + 1), &"y".repeat(MAX_EDGE_TEXT + 1));
        let codes: Vec<(String, String)> = text_problems("", &long, &[])
            .into_iter()
            .map(|p| (p.field, p.code))
            .collect();
        assert_eq!(
            codes,
            vec![
                ("body".to_owned(), "OUT_OF_RANGE".to_owned()),
                ("footer".to_owned(), "OUT_OF_RANGE".to_owned()),
            ]
        );
    }

    #[test]
    fn a_patch_tells_a_cleared_audience_from_one_not_sent() {
        let untouched: LetterKindPatch = serde_json::from_str("{}").unwrap();
        assert_eq!(untouched.audience, None);
        let cleared: LetterKindPatch = serde_json::from_str(r#"{"audience": null}"#).unwrap();
        assert_eq!(cleared.audience, Some(None));
        let set: LetterKindPatch =
            serde_json::from_str(r#"{"audience": {"min_service_months": 6}}"#).unwrap();
        assert_eq!(set.audience.unwrap().unwrap().min_service_months, Some(6));
        assert!(serde_json::from_str::<LetterKindPatch>(r#"{"code": "co_x"}"#).is_err());
    }
}
