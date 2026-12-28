//! The preview of a wording before it is saved (card T-0176 S1): the text HR is writing, filled
//! with an INVENTED employee fixed in this file (never a real person, so no personal data leaves
//! the editor and no read right on anybody is needed), with a watermark across the page and
//! without a verification code or QR code: a preview can never pass for an issued letter.
//!
//! The text goes through the same checks as a save (lengths, only catalog fields and the kind's
//! own questions) and the same single-pass filler, and reaches the Typst layout as string inputs.

use access::Caller;
use chrono::NaiveDate;
use kernel::AppError;
use people::letters::LetterFacts;
use people::payroll::ContractPay;
use serde::Deserialize;
use uuid::Uuid;

use crate::catalog::{DateStyle, format_styled};
use crate::kinds::{self, AnswerField, AnswerType, TemplateText};
use crate::render::{KindPrint, LAYOUT, kind_values, preview_inputs};
use crate::{Language, Letters, TEMPLATE_MANAGE, ensure_setup};

/// The reference printed on a preview.
pub const PREVIEW_REFERENCE: &str = "HR-00000000";

/// A wording to preview.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LetterPreviewInput {
    /// An existing kind: its questions are used unless `answer_fields` is sent.
    #[serde(default)]
    pub kind_code: Option<String>,
    pub language: Language,
    /// 1–200 characters.
    pub title: String,
    /// 1–8000 characters.
    pub body: String,
    #[serde(default)]
    pub header: String,
    #[serde(default)]
    pub footer: String,
    /// The questions as they are in the editor (a kind not saved yet, or changed questions).
    #[serde(default)]
    pub answer_fields: Option<Vec<AnswerField>>,
    pub date_style: DateStyle,
}

/// The invented employee of every preview. Synthetic values only.
pub fn sample_employee() -> LetterFacts {
    LetterFacts {
        id: Uuid::nil(),
        employee_code: "E-0000".to_owned(),
        full_name_ar: "سارة أحمد المثال".to_owned(),
        full_name_en: "Sara Ahmed Example".to_owned(),
        nationality: "SAU".to_owned(),
        gender: "FEMALE".to_owned(),
        active: true,
        hire_date: NaiveDate::from_ymd_opt(2021, 3, 1).unwrap_or_default(),
        end_date: None,
        legal_entity_id: Uuid::nil(),
        job_title_ar: Some("محاسبة".to_owned()),
        job_title_en: Some("Accountant".to_owned()),
        contract_type: Some("INDEFINITE".to_owned()),
        contract: Some(ContractPay {
            contract_id: Uuid::nil(),
            basic_salary: 1_000_000,
            housing_allowance: 250_000,
            other_allowances: 50_000,
            weekly_hours: 40,
        }),
    }
}

/// An example answer to each question: the label for TEXT, the preview day for DATE, the first
/// option for CHOICE.
pub fn sample_answers(
    fields: &[AnswerField],
    language: Language,
    today: NaiveDate,
    style: DateStyle,
) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|question| {
            let answer = match question.answer_type {
                AnswerType::Text => match language {
                    Language::Ar => question.label_ar.trim().to_owned(),
                    Language::En => question.label_en.trim().to_owned(),
                },
                AnswerType::Date => format_styled(today, style, language),
                AnswerType::Choice => question.options.first().cloned().unwrap_or_default(),
            };
            (question.key.clone(), answer)
        })
        .collect()
}

/// The preview PDF of `input` for the invented employee, as printed on `today` for the company
/// named `company` (Arabic, English) whose calendar setting is `company_calendar`.
pub fn render_preview(
    text: &TemplateText,
    language: Language,
    fields: &[AnswerField],
    date_style: DateStyle,
    company_calendar: &str,
    company: (&str, &str),
    today: NaiveDate,
) -> Result<Vec<u8>, documents::RenderError> {
    let inputs = preview_layout(
        text,
        language,
        fields,
        date_style.in_force(company_calendar),
        company,
        today,
    );
    documents::render_pdf(LAYOUT, &inputs)
}

/// The layout inputs of [`render_preview`] (`style` already in force).
pub fn preview_layout(
    text: &TemplateText,
    language: Language,
    fields: &[AnswerField],
    style: DateStyle,
    company: (&str, &str),
    today: NaiveDate,
) -> serde_json::Value {
    let answers = sample_answers(fields, language, today, style);
    let print = KindPrint {
        language,
        addressee: None,
        purpose: None,
        date_style: style,
        answers: &answers,
        reference: PREVIEW_REFERENCE,
    };
    let values = kind_values(&print, &sample_employee(), company, today);
    let date = values.get("letter.date").cloned().unwrap_or_default();
    preview_inputs(
        language,
        text,
        &values,
        match language {
            Language::Ar => company.0,
            Language::En => company.1,
        },
        &date,
        PREVIEW_REFERENCE,
    )
}

/// Needs `letters.template.manage` (company-wide). 404 unknown `kind_code`; 422 as a save
/// (`title` / `body` / `header` / `footer` OUT_OF_RANGE or UNKNOWN_PLACEHOLDER,
/// `answer_fields…`). Nothing is stored and nothing about a real person is read.
pub async fn preview(
    module: &Letters,
    caller: &Caller<'_>,
    input: &LetterPreviewInput,
) -> Result<Vec<u8>, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let kind = match &input.kind_code {
        Some(code) => Some(
            kinds::find(&mut tx, code)
                .await?
                .ok_or_else(AppError::not_found)?,
        ),
        None => None,
    };
    let fields = match (&input.answer_fields, kind) {
        (Some(fields), _) => fields.clone(),
        (None, Some(kind)) => kind.answer_fields,
        (None, None) => Vec::new(),
    };
    let text = TemplateText {
        title: input.title.clone(),
        body: input.body.clone(),
        header: input.header.clone(),
        footer: input.footer.clone(),
    };
    let mut problems = kinds::answer_field_problems(&fields);
    let keys: Vec<&str> = fields
        .iter()
        .map(|question| question.key.as_str())
        .collect();
    problems.extend(kinds::text_problems("", &text, &keys));
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let settings = tenancy::settings::current_settings(&mut tx).await?;
    let calendar = match settings.calendar_display {
        tenancy::settings::CalendarDisplay::HijriFirst => "HIJRI_FIRST",
        tenancy::settings::CalendarDisplay::GregorianFirst => "GREGORIAN_FIRST",
        tenancy::settings::CalendarDisplay::Both => "BOTH",
    };
    let (name_ar, name_en) = tenancy::settings::company_display_names(&mut tx).await?;
    tx.commit().await?;
    let name_ar = if name_ar.is_empty() {
        "شركة المثال".to_owned()
    } else {
        name_ar
    };
    let name_en = if name_en.is_empty() {
        "Example Company".to_owned()
    } else {
        name_en
    };
    let today = module.today();
    let (language, date_style) = (input.language, input.date_style);
    tokio::task::spawn_blocking(move || {
        render_preview(
            &text,
            language,
            &fields,
            date_style,
            calendar,
            (&name_ar, &name_en),
            today,
        )
    })
    .await
    .map_err(|_| AppError::internal())?
    .map_err(|error| {
        // The kind only: never the text.
        tracing::error!(error = %error, "letter preview render failed");
        AppError::internal()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LetterType;
    use crate::templates::default_template;

    const COMPANY: (&str, &str) = ("شركة المثال للتجارة", "Example Trading Co");

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()
    }

    fn text(title: &str, body: &str, header: &str, footer: &str) -> TemplateText {
        TemplateText {
            title: title.to_owned(),
            body: body.to_owned(),
            header: header.to_owned(),
            footer: footer.to_owned(),
        }
    }

    fn question(key: &str, label: &str, answer_type: AnswerType, options: &[&str]) -> AnswerField {
        AnswerField {
            key: key.to_owned(),
            label_ar: label.to_owned(),
            label_en: label.to_owned(),
            answer_type,
            options: options.iter().map(|o| (*o).to_owned()).collect(),
            required: true,
        }
    }

    /// Card step 1: a training letter with name, job, a course question and both date forms.
    #[test]
    fn a_company_wording_is_filled_for_the_invented_employee() {
        let wording = text(
            "Training letter",
            "{{employee.name}} ({{employee.job_title}}) attends {{request.course}} in {{request.city}}.\n\n\
             Issued {{letter.date.gregorian}} / {{letter.date.hijri}} / {{letter.date}}. Joined {{employee.hire_date}}.",
            "{{company.name_en}}",
            "Ref {{letter.reference}}",
        );
        let fields = [
            question("course", "Course name", AnswerType::Text, &[]),
            question("city", "City", AnswerType::Choice, &["Riyadh", "Jeddah"]),
        ];
        let inputs = preview_layout(
            &wording,
            Language::En,
            &fields,
            DateStyle::Hijri,
            COMPANY,
            day(),
        );
        assert_eq!(
            inputs["paragraphs"][0][0],
            "Sara Ahmed Example (Accountant) attends Course name in Riyadh."
        );
        assert_eq!(
            inputs["paragraphs"][1][0],
            "Issued 03/12/2026 / 23/06/1448 AH / 23/06/1448 AH. Joined 17/07/1442 AH."
        );
        assert_eq!(inputs["header"][0], "Example Trading Co");
        assert_eq!(inputs["footer"][0], "Ref HR-00000000");
        assert_eq!(inputs["date"], "23/06/1448 AH");
        assert_eq!(inputs["company"], "Example Trading Co");
    }

    /// A preview can never pass for a letter: watermark, no code, no QR, a fixed reference.
    #[test]
    fn a_preview_carries_the_watermark_and_no_verification_code() {
        for (language, mark) in [
            (Language::Ar, "معاينة — غير صالح"),
            (Language::En, "PREVIEW — not valid"),
        ] {
            let inputs = preview_layout(
                &text("T", "{{employee.name}}", "", ""),
                language,
                &[],
                DateStyle::Gregorian,
                COMPANY,
                day(),
            );
            assert_eq!(inputs["watermark"], mark);
            assert_eq!(inputs["code"], "");
            assert_eq!(inputs["qr"], "");
            assert_eq!(inputs["verify_url"], "");
            assert_eq!(inputs["reference"], PREVIEW_REFERENCE);
            let pdf = render_preview(
                &text("T", "{{employee.name}}", "", ""),
                language,
                &[],
                DateStyle::Gregorian,
                "BOTH",
                COMPANY,
                day(),
            )
            .unwrap();
            assert!(pdf.starts_with(b"%PDF-"));
        }
    }

    /// Rule L7: Typst syntax in the title, header, body, footer and in an answer is typeset as
    /// text. It reaches the layout unchanged as a string and the page still renders; a value that
    /// holds a token is not filled again.
    #[test]
    fn typst_syntax_in_text_and_answers_prints_literally() {
        let attacks = [
            "#read(\"/etc/passwd\")",
            "#import \"@preview/x:1.0.0\": *",
            "$x$",
            "#{1+1}",
            "]",
            "\\",
            "#sys.inputs",
            "*bold* _em_ `raw` <label> @ref",
        ];
        for attack in attacks {
            let wording = text(
                &format!("Title {attack}"),
                &format!("Body {attack} {{{{request.note}}}}"),
                &format!("Header {attack}"),
                &format!("Footer {attack}"),
            );
            // The answer of a TEXT question in a preview is its label.
            let fields = [question("note", attack, AnswerType::Text, &[])];
            let inputs = preview_layout(
                &wording,
                Language::En,
                &fields,
                DateStyle::Gregorian,
                COMPANY,
                day(),
            );
            assert_eq!(inputs["title"], format!("Title {attack}"));
            assert_eq!(
                inputs["paragraphs"][0][0],
                format!("Body {attack} {attack}")
            );
            assert_eq!(inputs["header"][0], format!("Header {attack}"));
            assert_eq!(inputs["footer"][0], format!("Footer {attack}"));
            let pdf = documents::render_pdf(LAYOUT, &inputs)
                .unwrap_or_else(|e| panic!("{attack}: {e:?}"));
            assert!(pdf.starts_with(b"%PDF-"));
        }
        // A value is inserted once: an answer that looks like a token stays as written.
        let fields = [question("note", "{{salary.total}}", AnswerType::Text, &[])];
        let inputs = preview_layout(
            &text("T", "{{request.note}}", "", ""),
            Language::En,
            &fields,
            DateStyle::Gregorian,
            COMPANY,
            day(),
        );
        assert_eq!(inputs["paragraphs"][0][0], "{{salary.total}}");
    }

    /// Rule L11: a long body flows on and still renders; the built-in wordings preview too.
    #[test]
    fn long_bodies_and_the_built_in_wordings_render() {
        let long =
            vec!["{{employee.name}} works here since {{employee.hire_date}}."; 120].join("\n\n");
        let pdf = render_preview(
            &text("Long letter", &long, "Header", "Footer"),
            Language::En,
            &[],
            DateStyle::Both,
            "BOTH",
            COMPANY,
            day(),
        )
        .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        for letter_type in LetterType::ALL {
            for language in Language::ALL {
                let (title, body) = default_template(letter_type, language);
                let pdf = render_preview(
                    &text(title, body, "", ""),
                    language,
                    &[],
                    DateStyle::Company,
                    "GREGORIAN_FIRST",
                    COMPANY,
                    day(),
                )
                .unwrap_or_else(|e| panic!("{letter_type:?} {language:?}: {e:?}"));
                assert!(pdf.starts_with(b"%PDF-"));
            }
        }
    }

    /// Every catalog field has a value for the invented employee, in all its forms.
    #[test]
    fn every_catalog_field_has_a_preview_value() {
        for language in Language::ALL {
            let print = KindPrint {
                language,
                addressee: None,
                purpose: None,
                date_style: DateStyle::Both,
                answers: &[],
                reference: PREVIEW_REFERENCE,
            };
            let values = kind_values(&print, &sample_employee(), COMPANY, day());
            for field in crate::catalog::FIELDS {
                assert!(
                    values.get(field.key).is_some_and(|v| !v.is_empty()),
                    "{}",
                    field.key
                );
                if field.date {
                    for form in ["gregorian", "hijri"] {
                        assert!(values.contains_key(&format!("{}.{form}", field.key)));
                    }
                }
            }
        }
    }
}
