//! Letter templates (card T-0123): one Arabic and one English variant of each letter type per
//! company. A template is PLAIN TEXT — a title and a body whose paragraphs are separated by blank
//! lines — with `{{placeholder}}` tokens from [`PLACEHOLDERS`]. It is never Typst markup: the
//! layout is code, the filled text reaches it as a string input (see `documents`).
//!
//! The built-in wording ([`default_template`]) is seeded the first time letters are used; HR edits
//! it with [`update`] (an unknown placeholder is refused).

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    Language, LetterType, Letters, TEMPLATE_MANAGE, TEMPLATE_READ, ensure_setup, field_error,
    query_failed,
};

pub const TEMPLATE_UPDATED: Action = Action::new("letters.template.update");
pub const MAX_TITLE: usize = 200;
pub const MAX_BODY: usize = 8000;

/// Every placeholder a template may use, with what it prints.
pub const PLACEHOLDERS: &[(&str, &str)] = &[
    (
        "employee.name",
        "Full name in the letter's language (Arabic or English)",
    ),
    ("employee.name_ar", "Full Arabic name"),
    ("employee.name_en", "Full English name"),
    ("employee.code", "Employee code"),
    (
        "employee.honorific",
        "السيد / السيدة or Mr. / Ms. (from the gender)",
    ),
    (
        "employee.nationality",
        "Nationality in the letter's language (ISO code when not in the built-in list)",
    ),
    (
        "employee.job_title",
        "Job title in the letter's language (— when none)",
    ),
    ("employee.hire_date", "Hire date (DD/MM/YYYY)"),
    (
        "employee.service_end",
        "End of service date, or تاريخه / date while still employed",
    ),
    (
        "employee.contract_type",
        "Contract type in the letter's language",
    ),
    ("salary.basic", "Basic salary, SAR with 2 decimals"),
    ("salary.housing", "Housing allowance, SAR with 2 decimals"),
    ("salary.other", "Other allowances, SAR with 2 decimals"),
    (
        "salary.total",
        "Basic + housing + other, SAR with 2 decimals",
    ),
    (
        "company.name",
        "Name of the employee's legal entity in the letter's language",
    ),
    (
        "letter.addressee",
        "The addressee given in the request (من يهمه الأمر / To whom it may concern when empty)",
    ),
    ("letter.purpose", "The purpose given in the request"),
    ("letter.date", "Issue date (DD/MM/YYYY)"),
    (
        "gender:…|…",
        "Masculine|feminine wording chosen by the employee's gender, e.g. {{gender:يعمل|تعمل}}",
    ),
];

/// Prefix of a gender switch token: `{{gender:masculine|feminine}}` (card T-0140, UAT L11).
pub const GENDER_PREFIX: &str = "gender:";

/// The (masculine, feminine) forms of a gender switch token, `None` for any other key. Exactly one
/// `|`; one side may be empty (a suffix such as `{{gender:|ة}}`), not both.
pub fn gender_forms(key: &str) -> Option<(&str, &str)> {
    let (masculine, feminine) = key.strip_prefix(GENDER_PREFIX)?.split_once('|')?;
    (!feminine.contains('|') && !(masculine.is_empty() && feminine.is_empty()))
        .then_some((masculine, feminine))
}

/// A letter template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterTemplate {
    pub id: Uuid,
    pub letter_type: LetterType,
    pub language: Language,
    pub title: String,
    /// Paragraphs separated by blank lines, with `{{placeholder}}` tokens.
    pub body: String,
    /// An inactive template cannot be requested.
    pub active: bool,
    pub updated_at: Timestamp,
}

/// One placeholder a template may use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Placeholder {
    /// Written as `{{key}}` in a template.
    pub key: String,
    pub description: String,
}

/// Every template of the company with the placeholder list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterTemplateList {
    pub items: Vec<LetterTemplate>,
    pub placeholders: Vec<Placeholder>,
}

/// A new wording of one template.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LetterTemplateInput {
    /// 1–200 characters.
    pub title: String,
    /// 1–8000 characters; only placeholders from the list.
    pub body: String,
    pub active: bool,
}

// --- placeholder text ---------------------------------------------------------------------------

/// The keys of the `{{…}}` tokens in `text`, in order (an unclosed `{{` is reported as `{{`).
pub fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                out.push(after[..end].trim().to_owned());
                rest = &after[end + 2..];
            }
            None => {
                out.push("{{".to_owned());
                break;
            }
        }
    }
    out
}

/// The tokens of `text` that are not placeholders.
pub fn unknown_placeholders(text: &str) -> Vec<String> {
    tokens(text)
        .into_iter()
        .filter(|key| {
            gender_forms(key).is_none() && !PLACEHOLDERS.iter().any(|(known, _)| known == key)
        })
        .collect()
}

/// `text` with every `{{key}}` replaced by `value(key)` (an unknown key prints as empty).
pub fn fill(text: &str, value: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                out.push_str(&value(after[..end].trim()));
                rest = &after[end + 2..];
            }
            None => {
                rest = &rest[start..];
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

// --- built-in wording ---------------------------------------------------------------------------

/// The built-in (title, body) of a letter type in a language.
pub fn default_template(
    letter_type: LetterType,
    language: Language,
) -> (&'static str, &'static str) {
    match (letter_type, language) {
        (LetterType::SalaryCertificate, Language::Ar) => (
            "شهادة تعريف بالراتب",
            "إلى: {{letter.addressee}}\n\n\
             تشهد {{company.name}} بأن {{employee.honorific}} {{employee.name}}، {{employee.nationality}} الجنسية، \
             {{gender:يعمل|تعمل}} لديها بوظيفة {{employee.job_title}} منذ تاريخ {{employee.hire_date}}، ولا {{gender:يزال|تزال}} على رأس العمل حتى تاريخه، \
             {{gender:ويتقاضى|وتتقاضى}} راتباً شهرياً إجمالياً قدره {{salary.total}} ريال سعودي، تفاصيله كالتالي:\n\n\
             الراتب الأساسي: {{salary.basic}} ريال\n\
             بدل السكن: {{salary.housing}} ريال\n\
             بدلات أخرى: {{salary.other}} ريال\n\n\
             وقد أُعطيت هذه الشهادة بناءً على {{gender:طلبه|طلبها}} دون أدنى مسؤولية على الشركة.",
        ),
        (LetterType::SalaryCertificate, Language::En) => (
            "Salary Certificate",
            "To: {{letter.addressee}}\n\n\
             This is to certify that {{employee.honorific}} {{employee.name}}, a {{employee.nationality}} national, \
             has been employed by {{company.name}} as {{employee.job_title}} since {{employee.hire_date}} and is still \
             in service, with a total monthly salary of SAR {{salary.total}}, made up as follows:\n\n\
             Basic salary: SAR {{salary.basic}}\n\
             Housing allowance: SAR {{salary.housing}}\n\
             Other allowances: SAR {{salary.other}}\n\n\
             This certificate is issued at the employee's request without any liability on the company.",
        ),
        (LetterType::Experience, Language::Ar) => (
            "شهادة خبرة",
            "إلى: {{letter.addressee}}\n\n\
             تشهد {{company.name}} بأن {{employee.honorific}} {{employee.name}}، {{employee.nationality}} الجنسية، \
             قد {{gender:عمل|عملت}} لديها بوظيفة {{employee.job_title}} خلال الفترة من {{employee.hire_date}} إلى {{employee.service_end}}، \
             وقد {{gender:كان|كانت}} طوال فترة {{gender:عمله|عملها}} مثالاً للجد والاجتهاد وحسن السيرة والسلوك.\n\n\
             وقد أُعطيت هذه الشهادة بناءً على {{gender:طلبه|طلبها}} دون أدنى مسؤولية على الشركة.",
        ),
        (LetterType::Experience, Language::En) => (
            "Experience Certificate",
            "To: {{letter.addressee}}\n\n\
             This is to certify that {{employee.honorific}} {{employee.name}}, a {{employee.nationality}} national, \
             worked for {{company.name}} as {{employee.job_title}} from {{employee.hire_date}} to {{employee.service_end}}. \
             Throughout this period the employee showed diligence and good conduct.\n\n\
             This certificate is issued at the employee's request without any liability on the company.",
        ),
        (LetterType::Noc, Language::Ar) => (
            "خطاب عدم ممانعة",
            "إلى: {{letter.addressee}}\n\n\
             تفيد {{company.name}} بأن {{employee.honorific}} {{employee.name}}، {{employee.nationality}} الجنسية، \
             {{gender:يعمل|تعمل}} لديها بوظيفة {{employee.job_title}} منذ تاريخ {{employee.hire_date}}، ولا تمانع الشركة من: {{letter.purpose}}.\n\n\
             وقد أُعطي هذا الخطاب بناءً على {{gender:طلبه|طلبها}} دون أدنى مسؤولية على الشركة.",
        ),
        (LetterType::Noc, Language::En) => (
            "No Objection Letter",
            "To: {{letter.addressee}}\n\n\
             {{company.name}} confirms that {{employee.honorific}} {{employee.name}}, a {{employee.nationality}} national, \
             has been employed as {{employee.job_title}} since {{employee.hire_date}}, and the company has no objection to: \
             {{letter.purpose}}.\n\n\
             This letter is issued at the employee's request without any liability on the company.",
        ),
        (LetterType::Embassy, Language::Ar) => (
            "خطاب تعريف إلى السفارة",
            "إلى: سفارة {{letter.addressee}}\n\n\
             تحية طيبة وبعد،\n\n\
             تفيد {{company.name}} بأن {{employee.honorific}} {{employee.name}}، {{employee.nationality}} الجنسية، \
             {{gender:يعمل|تعمل}} لديها بوظيفة {{employee.job_title}} منذ تاريخ {{employee.hire_date}} براتب شهري إجمالي قدره \
             {{salary.total}} ريال سعودي، ولا تمانع الشركة من {{gender:منحه|منحها}} التأشيرة لغرض: {{letter.purpose}}، \
             على أن {{gender:يعود لمباشرة عمله بعد انتهاء إجازته|تعود لمباشرة عملها بعد انتهاء إجازتها}}.\n\n\
             وتفضلوا بقبول فائق الاحترام.",
        ),
        (LetterType::Embassy, Language::En) => (
            "Letter to the Embassy",
            "To: The Embassy of {{letter.addressee}}\n\n\
             Dear Sir or Madam,\n\n\
             {{company.name}} confirms that {{employee.honorific}} {{employee.name}}, a {{employee.nationality}} national, \
             has been employed as {{employee.job_title}} since {{employee.hire_date}} with a total monthly salary of \
             SAR {{salary.total}}. The company has no objection to granting the employee a visa for: {{letter.purpose}}, \
             and the employee will resume work at the end of the leave.\n\n\
             Yours faithfully.",
        ),
        (LetterType::SalaryTransfer, Language::Ar) => (
            "خطاب تحويل راتب",
            "إلى: {{letter.addressee}}\n\n\
             تحية طيبة وبعد،\n\n\
             تفيد {{company.name}} بأن {{employee.honorific}} {{employee.name}}، {{employee.nationality}} الجنسية، \
             رقم الموظف {{employee.code}}، {{gender:يعمل|تعمل}} لديها بوظيفة {{employee.job_title}} منذ تاريخ {{employee.hire_date}} \
             براتب شهري إجمالي قدره {{salary.total}} ريال سعودي، وتلتزم الشركة بتحويل {{gender:راتبه الشهري إلى حسابه|راتبها الشهري إلى حسابها}} لديكم، \
             وعدم تحويله إلى جهة أخرى إلا بعد الحصول على خطاب إخلاء طرف منكم.\n\n\
             وتفضلوا بقبول فائق الاحترام.",
        ),
        (LetterType::SalaryTransfer, Language::En) => (
            "Salary Transfer Letter",
            "To: {{letter.addressee}}\n\n\
             Dear Sir or Madam,\n\n\
             {{company.name}} confirms that {{employee.honorific}} {{employee.name}}, a {{employee.nationality}} national, \
             employee number {{employee.code}}, has been employed as {{employee.job_title}} since {{employee.hire_date}} \
             with a total monthly salary of SAR {{salary.total}}. The company undertakes to transfer the employee's \
             monthly salary to the employee's account with your bank and not to transfer it elsewhere without a \
             clearance letter from your bank.\n\n\
             Yours faithfully.",
        ),
    }
}

/// Inserts the built-in templates the company does not have yet.
pub(crate) async fn ensure_defaults(tx: &mut TenantTx) -> Result<(), AppError> {
    for letter_type in LetterType::ALL {
        for language in Language::ALL {
            let (title, body) = default_template(letter_type, language);
            sqlx::query(
                "INSERT INTO letter_templates (tenant_id, letter_type, language, title, body) \
                 VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tenant_id, letter_type, language) DO NOTHING",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(letter_type.db_value())
            .bind(language.db_value())
            .bind(title)
            .bind(body)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("seed letter template"))?;
        }
    }
    Ok(())
}

// --- services -----------------------------------------------------------------------------------

/// Needs `letters.template.read` (company-wide). Seeds the defaults on first use.
pub async fn list(module: &Letters, caller: &Caller<'_>) -> Result<LetterTemplateList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_READ).await?;
    ensure_setup(&mut tx).await?;
    let rows = sqlx::query(
        "SELECT id, letter_type, language, title, body, active, updated_at FROM letter_templates \
         WHERE tenant_id = $1 ORDER BY letter_type, language",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list letter templates"))?;
    let items = rows
        .iter()
        .map(to_template)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode letter template"))?;
    tx.commit().await?;
    Ok(LetterTemplateList {
        items,
        placeholders: PLACEHOLDERS
            .iter()
            .map(|(key, description)| Placeholder {
                key: (*key).to_owned(),
                description: (*description).to_owned(),
            })
            .collect(),
    })
}

/// Needs `letters.template.manage` (company-wide). Field errors: title / body length, unknown
/// placeholders (`UNKNOWN_PLACEHOLDER`, one per token). Audited (lengths only, no text).
pub async fn update(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    letter_type: LetterType,
    language: Language,
    input: &LetterTemplateInput,
) -> Result<LetterTemplate, AppError> {
    let title = input.title.trim();
    let body = input.body.trim();
    let mut problems = Vec::new();
    if title.is_empty() || title.chars().count() > MAX_TITLE {
        problems.push(field_error("title", "OUT_OF_RANGE"));
    }
    if body.is_empty() || body.chars().count() > MAX_BODY {
        problems.push(field_error("body", "OUT_OF_RANGE"));
    }
    if !unknown_placeholders(title).is_empty() {
        problems.push(field_error("title", "UNKNOWN_PLACEHOLDER"));
    }
    if !unknown_placeholders(body).is_empty() {
        problems.push(field_error("body", "UNKNOWN_PLACEHOLDER"));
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
    let row = sqlx::query(
        "UPDATE letter_templates SET title = $4, body = $5, active = $6 \
         WHERE tenant_id = $1 AND letter_type = $2 AND language = $3 \
         RETURNING id, letter_type, language, title, body, active, updated_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(letter_type.db_value())
    .bind(language.db_value())
    .bind(title)
    .bind(body)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("update letter template"))?;
    let template = to_template(&row).map_err(query_failed("decode letter template"))?;
    // T-0176 L2: every save is also a new immutable version of the built-in kind's wording.
    let version = crate::kinds::record_builtin_version(
        &mut tx,
        letter_type,
        language,
        (title, body),
        caller.principal.membership_id,
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TEMPLATE_UPDATED,
            entity_type: "letter_template",
            entity_id: Some(template.id),
            before: None,
            after: Some(json!({
                "letter_type": letter_type, "language": language, "active": input.active,
                "title_chars": title.chars().count(), "body_chars": body.chars().count(),
                "version_no": version,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(template)
}

/// The template of a type and language (seeded first), for a request or the render job.
pub(crate) async fn find(
    tx: &mut TenantTx,
    letter_type: LetterType,
    language: Language,
) -> Result<LetterTemplate, AppError> {
    ensure_defaults(tx).await?;
    let row = sqlx::query(
        "SELECT id, letter_type, language, title, body, active, updated_at FROM letter_templates \
         WHERE tenant_id = $1 AND letter_type = $2 AND language = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(letter_type.db_value())
    .bind(language.db_value())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find letter template"))?;
    to_template(&row).map_err(query_failed("decode letter template"))
}

fn to_template(row: &sqlx::postgres::PgRow) -> Result<LetterTemplate, sqlx::Error> {
    let letter_type: String = row.try_get("letter_type")?;
    let language: String = row.try_get("language")?;
    let updated: DateTime<Utc> = row.try_get("updated_at")?;
    Ok(LetterTemplate {
        id: row.try_get("id")?,
        letter_type: LetterType::from_db(&letter_type)
            .ok_or_else(|| sqlx::Error::Decode("unknown letter type".into()))?,
        language: Language::from_db(&language)
            .ok_or_else(|| sqlx::Error::Decode("unknown language".into()))?,
        title: row.try_get("title")?,
        body: row.try_get("body")?,
        active: row.try_get("active")?,
        updated_at: Timestamp::from_datetime(updated),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_uses_known_placeholders_only() {
        for letter_type in LetterType::ALL {
            for language in Language::ALL {
                let (title, body) = default_template(letter_type, language);
                assert!(title.chars().count() <= MAX_TITLE);
                assert!(body.chars().count() <= MAX_BODY);
                assert_eq!(unknown_placeholders(title), Vec::<String>::new());
                assert_eq!(
                    unknown_placeholders(body),
                    Vec::<String>::new(),
                    "{letter_type:?} {language:?}"
                );
            }
        }
    }

    #[test]
    fn salary_letters_print_the_salary_and_purpose_letters_the_purpose() {
        for letter_type in LetterType::ALL {
            for language in Language::ALL {
                let keys = tokens(default_template(letter_type, language).1);
                assert_eq!(
                    keys.iter().any(|k| k == "salary.total"),
                    letter_type.shows_salary(),
                    "{letter_type:?} {language:?}"
                );
                if letter_type.needs_purpose() {
                    assert!(keys.iter().any(|k| k == "letter.purpose"));
                }
            }
        }
    }

    #[test]
    fn tokens_and_fill() {
        assert_eq!(tokens("a {{ x.y }} b {{z}}"), vec!["x.y", "z"]);
        assert_eq!(tokens("a {{x"), vec!["{{"]);
        assert_eq!(
            unknown_placeholders("{{employee.name}} {{nope}}"),
            vec!["nope"]
        );
        let filled = fill("Dear {{employee.name}}, {{x}}! {{open", |key| match key {
            "employee.name" => "Sara".to_owned(),
            _ => String::new(),
        });
        assert_eq!(filled, "Dear Sara, ! {{open");
        // A value is inserted once, never re-scanned for tokens.
        assert_eq!(fill("{{a}}", |_| "{{a}}".to_owned()), "{{a}}");
    }
}
