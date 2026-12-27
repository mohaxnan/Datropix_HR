//! From a letter request to its PDF (card T-0123): the people facts (names, job title, contract
//! pay), the legal entity's name, the template filled with the placeholder values, then the Typst
//! layout `letter.typ` (rendered by the `documents` crate on a blocking thread) with the
//! verification code and its QR code.
//!
//! The verification code: 80 random bits (ring `SystemRandom`) in Crockford base32, printed as
//! `XXXX-XXXX-XXXX-XXXX`. Only its SHA-256 is stored; a code typed back is normalized first (case,
//! dashes, spaces, O → 0, I / L → 1).

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use people::letters::LetterFacts;
use ring::rand::SecureRandom;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::catalog::DateStyle;
use crate::kinds::TemplateText;
use crate::templates::{LetterTemplate, fill};
use crate::{Language, LetterType};

/// The letter layout (Typst source, part of the code).
pub const LAYOUT: &str = include_str!("letter.typ");

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Characters of a code without dashes.
pub const CODE_LEN: usize = 16;

/// What the request asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LetterRequest {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub letter_type: LetterType,
    pub language: Language,
    pub addressee: Option<String>,
    pub purpose: Option<String>,
    /// The company letter number printed as the reference; `None` = `HR-` + 8 hex digits
    /// ([`reference`]).
    pub number: Option<String>,
}

/// A rendered letter.
#[derive(Debug, Clone)]
pub struct Rendered {
    pub pdf: Vec<u8>,
    pub pdf_sha256: Vec<u8>,
    /// The printed code (shown once in the PDF; only its hash is stored).
    pub code: String,
    pub verification_hash: Vec<u8>,
}

/// A fresh verification code `XXXX-XXXX-XXXX-XXXX`.
pub fn new_code() -> Result<String, AppError> {
    let mut bytes = [0u8; 10];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| AppError::internal())?;
    // 80 bits → 16 groups of 5 bits.
    let mut bits: u128 = 0;
    for byte in bytes {
        bits = (bits << 8) | u128::from(byte);
    }
    let mut code = String::with_capacity(CODE_LEN + 3);
    for i in 0..CODE_LEN {
        if i > 0 && i % 4 == 0 {
            code.push('-');
        }
        let shift = 5 * (CODE_LEN - 1 - i);
        let index = usize::try_from((bits >> shift) & 0x1f).unwrap_or_default();
        code.push(char::from(CROCKFORD[index]));
    }
    Ok(code)
}

/// The canonical form of a typed code (`None` = cannot be a code).
pub fn normalize_code(input: &str) -> Option<String> {
    let mut out = String::with_capacity(CODE_LEN);
    for c in input.chars() {
        let c = match c.to_ascii_uppercase() {
            '-' | ' ' => continue,
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        if !c.is_ascii() || !CROCKFORD.contains(&(c as u8)) {
            return None;
        }
        out.push(c);
        if out.len() > CODE_LEN {
            return None;
        }
    }
    (out.len() == CODE_LEN).then_some(out)
}

/// SHA-256 of a normalized code.
pub fn code_hash(normalized: &str) -> Vec<u8> {
    ring::digest::digest(&ring::digest::SHA256, normalized.as_bytes())
        .as_ref()
        .to_vec()
}

/// `halalas` as `12,500.00`.
pub fn format_money(halalas: i64) -> String {
    let sign = if halalas < 0 { "-" } else { "" };
    let abs = halalas.unsigned_abs();
    let riyals = (abs / 100).to_string();
    let mut grouped = String::with_capacity(riyals.len() + riyals.len() / 3);
    for (i, c) in riyals.chars().enumerate() {
        if i > 0 && (riyals.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{sign}{grouped}.{:02}", abs % 100)
}

/// `DD/MM/YYYY`.
pub fn format_date(date: NaiveDate) -> String {
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

/// The nationality's name in the letter's language (the ISO code when not listed).
pub fn nationality_name(code: &str, language: Language) -> String {
    const NAMES: &[(&str, &str, &str)] = &[
        ("SAU", "سعودي", "Saudi"),
        ("EGY", "مصري", "Egyptian"),
        ("JOR", "أردني", "Jordanian"),
        ("SYR", "سوري", "Syrian"),
        ("LBN", "لبناني", "Lebanese"),
        ("YEM", "يمني", "Yemeni"),
        ("SDN", "سوداني", "Sudanese"),
        ("PSE", "فلسطيني", "Palestinian"),
        ("IRQ", "عراقي", "Iraqi"),
        ("MAR", "مغربي", "Moroccan"),
        ("TUN", "تونسي", "Tunisian"),
        ("DZA", "جزائري", "Algerian"),
        ("IND", "هندي", "Indian"),
        ("PAK", "باكستاني", "Pakistani"),
        ("BGD", "بنغلاديشي", "Bangladeshi"),
        ("PHL", "فلبيني", "Filipino"),
        ("NPL", "نيبالي", "Nepali"),
        ("LKA", "سريلانكي", "Sri Lankan"),
        ("IDN", "إندونيسي", "Indonesian"),
        ("KEN", "كيني", "Kenyan"),
        ("ETH", "إثيوبي", "Ethiopian"),
        ("TUR", "تركي", "Turkish"),
        ("GBR", "بريطاني", "British"),
        ("USA", "أمريكي", "American"),
    ];
    NAMES
        .iter()
        .find(|(iso, _, _)| *iso == code)
        .map(|(_, ar, en)| match language {
            Language::Ar => (*ar).to_owned(),
            Language::En => (*en).to_owned(),
        })
        .unwrap_or_else(|| code.to_owned())
}

/// Internal value (never a template placeholder): the employee's gender, for `{{gender:…|…}}`.
const GENDER_KEY: &str = "employee.gender";

/// The text of a `{{key}}` token: a placeholder value, or the form of a gender switch that
/// matches the employee (masculine when the gender is unknown).
pub fn resolve<K>(key: &str, values: &HashMap<K, String>) -> String
where
    K: std::borrow::Borrow<str> + std::hash::Hash + Eq,
{
    if let Some((masculine, feminine)) = crate::templates::gender_forms(key) {
        let female = values.get(GENDER_KEY).is_some_and(|g| g == "FEMALE");
        return if female { feminine } else { masculine }.to_owned();
    }
    values.get(key).cloned().unwrap_or_default()
}

/// The value of every placeholder for this letter.
pub fn placeholder_values(
    request: &LetterRequest,
    facts: &LetterFacts,
    company: (&str, &str),
    issued_on: NaiveDate,
) -> HashMap<&'static str, String> {
    base_values(
        request.language,
        request.addressee.as_deref(),
        request.purpose.as_deref(),
        facts,
        company,
        issued_on,
    )
}

/// What a company kind's letter prints besides the employee: its date style in force, the answers
/// given with the request and the printed reference.
#[derive(Debug, Clone, Copy)]
pub struct KindPrint<'a> {
    pub language: Language,
    pub addressee: Option<&'a str>,
    pub purpose: Option<&'a str>,
    /// Never `COMPANY`: resolved with [`DateStyle::in_force`].
    pub date_style: DateStyle,
    /// (answer key, printed value) of the kind's request questions.
    pub answers: &'a [(String, String)],
    pub reference: &'a str,
}

/// The value of every catalog field ([`crate::catalog::FIELDS`]) for a company kind's letter: the
/// built-in values, the Arabic and English forms of the name-like fields, the three forms of
/// every date and the request answers as `request.<key>`.
pub fn kind_values(
    print: &KindPrint<'_>,
    facts: &LetterFacts,
    company: (&str, &str),
    issued_on: NaiveDate,
) -> HashMap<String, String> {
    let base = base_values(
        print.language,
        print.addressee,
        print.purpose,
        facts,
        company,
        issued_on,
    );
    let mut values: HashMap<String, String> = base
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
    let dash = || "—".to_owned();
    values.insert(
        "employee.job_title_ar".to_owned(),
        facts.job_title_ar.clone().unwrap_or_else(dash),
    );
    values.insert(
        "employee.job_title_en".to_owned(),
        facts.job_title_en.clone().unwrap_or_else(dash),
    );
    values.insert("company.name_ar".to_owned(), company.0.to_owned());
    values.insert("company.name_en".to_owned(), company.1.to_owned());
    values.insert("letter.reference".to_owned(), print.reference.to_owned());
    let still_employed = match print.language {
        Language::Ar => "تاريخه",
        Language::En => "date",
    };
    for (key, day) in [
        ("employee.hire_date", Some(facts.hire_date)),
        ("employee.service_end", facts.end_date),
        ("letter.date", Some(issued_on)),
    ] {
        crate::catalog::insert_date(
            &mut values,
            key,
            day,
            still_employed,
            print.date_style,
            print.language,
        );
    }
    for (key, answer) in print.answers {
        values.insert(
            format!("{}{key}", crate::catalog::REQUEST_PREFIX),
            answer.clone(),
        );
    }
    values
}

fn base_values(
    language: Language,
    addressee: Option<&str>,
    purpose: Option<&str>,
    facts: &LetterFacts,
    company: (&str, &str),
    issued_on: NaiveDate,
) -> HashMap<&'static str, String> {
    let ar = language == Language::Ar;
    let pick = |a: &str, e: &str| if ar { a.to_owned() } else { e.to_owned() };
    let dash = "—".to_owned();
    let pay = facts.contract.as_ref();
    let money = |value: Option<i64>| value.map(format_money).unwrap_or_else(|| dash.clone());
    let total = pay.map(|p| p.basic_salary + p.housing_allowance + p.other_allowances);
    let female = facts.gender == "FEMALE";
    let mut values = HashMap::new();
    values.insert(
        "employee.name",
        pick(&facts.full_name_ar, &facts.full_name_en),
    );
    values.insert("employee.name_ar", facts.full_name_ar.clone());
    values.insert("employee.name_en", facts.full_name_en.clone());
    values.insert("employee.code", facts.employee_code.clone());
    values.insert(
        "employee.honorific",
        match (ar, female) {
            (true, false) => "السيد".to_owned(),
            (true, true) => "السيدة".to_owned(),
            (false, false) => "Mr.".to_owned(),
            (false, true) => "Ms.".to_owned(),
        },
    );
    let nationality = nationality_name(&facts.nationality, language);
    // T-0140 (UAT L11): the Arabic adjective agrees with a woman (سعودي → سعودية); an unlisted
    // nationality prints as its ISO code and stays as it is.
    let listed = nationality != facts.nationality;
    values.insert(
        "employee.nationality",
        if ar && female && listed {
            format!("{nationality}ة")
        } else {
            nationality
        },
    );
    values.insert(
        GENDER_KEY,
        if female { "FEMALE" } else { "MALE" }.to_owned(),
    );
    let title = if ar {
        facts.job_title_ar.clone()
    } else {
        facts.job_title_en.clone()
    };
    values.insert("employee.job_title", title.unwrap_or_else(|| dash.clone()));
    values.insert("employee.hire_date", format_date(facts.hire_date));
    values.insert(
        "employee.service_end",
        facts
            .end_date
            .map(format_date)
            .unwrap_or_else(|| pick("تاريخه", "date")),
    );
    values.insert(
        "employee.contract_type",
        match facts.contract_type.as_deref() {
            Some("FIXED") => pick("محدد المدة", "Fixed-term"),
            Some("INDEFINITE") => pick("غير محدد المدة", "Indefinite"),
            _ => dash.clone(),
        },
    );
    values.insert("salary.basic", money(pay.map(|p| p.basic_salary)));
    values.insert("salary.housing", money(pay.map(|p| p.housing_allowance)));
    values.insert("salary.other", money(pay.map(|p| p.other_allowances)));
    values.insert("salary.total", money(total));
    values.insert("company.name", pick(company.0, company.1));
    values.insert(
        "letter.addressee",
        addressee
            .filter(|a| !a.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| pick("من يهمه الأمر", "To whom it may concern")),
    );
    values.insert(
        "letter.purpose",
        purpose.map(str::to_owned).unwrap_or_else(|| dash.clone()),
    );
    values.insert("letter.date", format_date(issued_on));
    values
}

/// The layout inputs of a letter.
pub fn layout_inputs(
    request: &LetterRequest,
    template: &LetterTemplate,
    values: &HashMap<&'static str, String>,
    company: (&str, &str),
    issued_on: NaiveDate,
    code: &str,
    verify_url: &str,
) -> Result<Value, AppError> {
    let ar = request.language == Language::Ar;
    let value = |key: &str| resolve(key, values);
    let title = fill(&template.title, value);
    let body = fill(&template.body, value);
    let paragraphs = paragraphs_of(&body);
    let qr = documents::qr_svg(verify_url).map_err(|_| AppError::internal())?;
    Ok(json!({
        "lang": if ar { "ar" } else { "en" },
        "company": if ar { company.0 } else { company.1 },
        "date_label": if ar { "التاريخ" } else { "Date" },
        "date": format_date(issued_on),
        "ref_label": if ar { "الرقم" } else { "Ref." },
        "reference": request.number.clone().unwrap_or_else(|| reference(request.id)),
        "title": title,
        "paragraphs": paragraphs,
        "sign": if ar { "إدارة الموارد البشرية" } else { "Human Resources" },
        "verify_label": if ar {
            "للتحقق من صحة هذا الخطاب امسح الرمز أو افتح الرابط وأدخل الرمز:"
        } else {
            "To verify this letter, scan the code or open the link and enter the code:"
        },
        "verify_url": verify_url,
        "code": code,
        "qr": qr,
    }))
}

/// The paragraphs of a filled body: split at blank lines, each a list of its non-empty lines.
fn paragraphs_of(body: &str) -> Vec<Vec<String>> {
    body.replace("\r\n", "\n")
        .split("\n\n")
        .map(lines_of)
        .filter(|lines| !lines.is_empty())
        .collect()
}

fn lines_of(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The preview mark printed across the page.
pub const fn watermark(language: Language) -> &'static str {
    match language {
        Language::Ar => "معاينة — غير صالح",
        Language::En => "PREVIEW — not valid",
    }
}

/// The layout inputs of a PREVIEW of a company kind's wording (T-0176 S1): header, title, body
/// and footer filled once with `values` (a value is never scanned again, rule L7), the preview
/// watermark, and NO verification code or QR code: a preview can never pass for a letter.
pub fn preview_inputs(
    language: Language,
    text: &TemplateText,
    values: &HashMap<String, String>,
    company: &str,
    date: &str,
    reference: &str,
) -> Value {
    let ar = language == Language::Ar;
    let value = |key: &str| resolve(key, values);
    json!({
        "lang": if ar { "ar" } else { "en" },
        "company": company,
        "date_label": if ar { "التاريخ" } else { "Date" },
        "date": date,
        "ref_label": if ar { "الرقم" } else { "Ref." },
        "reference": reference,
        "title": fill(text.title.trim(), value),
        "header": lines_of(&fill(&text.header, value)),
        "paragraphs": paragraphs_of(&fill(&text.body, value)),
        "footer": lines_of(&fill(&text.footer, value)),
        "sign": if ar { "إدارة الموارد البشرية" } else { "Human Resources" },
        "watermark": watermark(language),
        "verify_label": "",
        "verify_url": "",
        "code": "",
        "qr": "",
    })
}

/// The printed reference of a letter: `HR-` + the first 8 hex digits of its id.
pub fn reference(id: Uuid) -> String {
    let simple = id.simple().to_string().to_uppercase();
    format!("HR-{}", &simple[..8])
}

/// The verification page of a code: `<web origin>/verify/<code>`.
pub fn verify_url(web_origin: &str, code: &str) -> String {
    format!("{}/verify/{code}", web_origin.trim_end_matches('/'))
}

/// The (Arabic, English) name of the legal entity a letter is printed for.
pub(crate) async fn company_of(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
) -> Result<(String, String), AppError> {
    tenancy::legal_entities::names(tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == legal_entity_id)
        .map(|(_, ar, en)| (ar, en))
        .ok_or_else(AppError::internal)
}

/// The company's `display.calendar` setting as its code (what [`DateStyle::in_force`] reads).
pub(crate) async fn company_calendar(tx: &mut TenantTx) -> Result<&'static str, AppError> {
    let settings = tenancy::settings::current_settings(tx).await?;
    Ok(match settings.calendar_display {
        tenancy::settings::CalendarDisplay::HijriFirst => "HIJRI_FIRST",
        tenancy::settings::CalendarDisplay::GregorianFirst => "GREGORIAN_FIRST",
        tenancy::settings::CalendarDisplay::Both => "BOTH",
    })
}

/// Renders the letter `request` with `template` as issued on `issued_on`, in the caller's
/// transaction (reads people + tenancy). The Typst compile runs on a blocking thread.
pub async fn render(
    tx: &mut TenantTx,
    request: &LetterRequest,
    template: &LetterTemplate,
    issued_on: NaiveDate,
    web_origin: &str,
) -> Result<Rendered, AppError> {
    let facts = people::letters::letter_facts(tx, request.employee_id, issued_on)
        .await?
        .ok_or_else(AppError::internal)?;
    let (company_ar, company_en) = company_of(tx, facts.legal_entity_id).await?;
    let company = (company_ar.as_str(), company_en.as_str());
    let code = new_code()?;
    let url = verify_url(web_origin, &code);
    let values = placeholder_values(request, &facts, company, issued_on);
    let inputs = layout_inputs(request, template, &values, company, issued_on, &code, &url)?;
    compile(inputs, code).await
}

/// The fields a company kind's wording prints that have no value for this employee (rule L5), in
/// order, each once: a value that is empty or the "—" of a missing fact. Request answers are left
/// out (an optional question may stay unanswered) and so is the gender switch.
pub fn missing_values(text: &TemplateText, values: &HashMap<String, String>) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    for part in [&text.header, &text.title, &text.body, &text.footer] {
        for key in crate::templates::tokens(part) {
            if crate::templates::gender_forms(&key).is_some()
                || key.starts_with(crate::catalog::REQUEST_PREFIX)
            {
                continue;
            }
            let empty = values
                .get(&key)
                .is_none_or(|value| value.trim().is_empty() || value.trim() == "—");
            if empty && !missing.contains(&key) {
                missing.push(key);
            }
        }
    }
    missing
}

/// The layout inputs of an ISSUED letter of a company kind: the wording filled once with `values`
/// (rule L7), the verification code and its QR code, no watermark.
pub fn kind_inputs(
    language: Language,
    text: &TemplateText,
    values: &HashMap<String, String>,
    company: &str,
    reference: &str,
    code: &str,
    verify_url: &str,
) -> Result<Value, AppError> {
    let ar = language == Language::Ar;
    let date = values.get("letter.date").cloned().unwrap_or_default();
    let mut inputs = preview_inputs(language, text, values, company, &date, reference);
    let qr = documents::qr_svg(verify_url).map_err(|_| AppError::internal())?;
    let Some(fields) = inputs.as_object_mut() else {
        return Err(AppError::internal());
    };
    fields.remove("watermark");
    fields.insert(
        "verify_label".to_owned(),
        json!(if ar {
            "للتحقق من صحة هذا الخطاب امسح الرمز أو افتح الرابط وأدخل الرمز:"
        } else {
            "To verify this letter, scan the code or open the link and enter the code:"
        }),
    );
    fields.insert("verify_url".to_owned(), json!(verify_url));
    fields.insert("code".to_owned(), json!(code));
    fields.insert("qr".to_owned(), json!(qr));
    Ok(inputs)
}

/// Renders a letter of a company kind from its filled `values` (see [`kind_values`]) with a new
/// verification code.
pub async fn render_kind(
    language: Language,
    text: &TemplateText,
    values: &HashMap<String, String>,
    company: (&str, &str),
    reference: &str,
    web_origin: &str,
) -> Result<Rendered, AppError> {
    let code = new_code()?;
    let url = verify_url(web_origin, &code);
    let company = match language {
        Language::Ar => company.0,
        Language::En => company.1,
    };
    let inputs = kind_inputs(language, text, values, company, reference, &code, &url)?;
    compile(inputs, code).await
}

/// Compiles the layout with `inputs` on a blocking thread and hashes the PDF and the code.
async fn compile(inputs: Value, code: String) -> Result<Rendered, AppError> {
    let pdf = tokio::task::spawn_blocking(move || documents::render_pdf(LAYOUT, &inputs))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| {
            // The kind only: never the inputs (personal data).
            tracing::error!(error = %error, "letter render failed");
            AppError::internal()
        })?;
    let pdf_sha256 = ring::digest::digest(&ring::digest::SHA256, &pdf)
        .as_ref()
        .to_vec();
    let normalized = normalize_code(&code).ok_or_else(AppError::internal)?;
    Ok(Rendered {
        pdf,
        pdf_sha256,
        verification_hash: code_hash(&normalized),
        code,
    })
}

#[cfg(test)]
mod tests {
    use people::payroll::ContractPay;

    use super::*;
    use crate::templates::default_template;

    fn facts() -> LetterFacts {
        LetterFacts {
            id: Uuid::nil(),
            employee_code: "E-0042".to_owned(),
            full_name_ar: "سارة أحمد".to_owned(),
            full_name_en: "Sara Ahmed".to_owned(),
            nationality: "SAU".to_owned(),
            gender: "FEMALE".to_owned(),
            active: true,
            hire_date: NaiveDate::from_ymd_opt(2021, 3, 1).unwrap(),
            end_date: None,
            legal_entity_id: Uuid::nil(),
            job_title_ar: Some("محاسبة".to_owned()),
            job_title_en: Some("Accountant".to_owned()),
            contract_type: Some("INDEFINITE".to_owned()),
            contract: Some(ContractPay {
                contract_id: Uuid::nil(),
                basic_salary: 1_000_000,
                housing_allowance: 250_000,
                other_allowances: 50_050,
                weekly_hours: 40,
            }),
        }
    }

    fn request(letter_type: LetterType, language: Language) -> LetterRequest {
        LetterRequest {
            id: Uuid::from_u128(0xabcdef12_0000_0000_0000_000000000000),
            employee_id: Uuid::nil(),
            letter_type,
            language,
            addressee: Some("Example Bank".to_owned()),
            purpose: Some("tourism".to_owned()),
            number: None,
        }
    }

    fn template(letter_type: LetterType, language: Language) -> LetterTemplate {
        let (title, body) = default_template(letter_type, language);
        LetterTemplate {
            id: Uuid::nil(),
            letter_type,
            language,
            title: title.to_owned(),
            body: body.to_owned(),
            active: true,
            updated_at: kernel::Timestamp::from_datetime(chrono::DateTime::UNIX_EPOCH),
        }
    }

    #[test]
    fn codes_are_random_well_formed_and_normalize() {
        let code = new_code().unwrap();
        assert_eq!(code.len(), CODE_LEN + 3);
        assert_ne!(code, new_code().unwrap());
        let normalized = normalize_code(&code).unwrap();
        assert_eq!(normalized.len(), CODE_LEN);
        assert_eq!(
            normalize_code(&code.to_lowercase().replace('-', " ")),
            Some(normalized.clone())
        );
        assert_eq!(
            normalize_code("oooo-iiii-llll-2222"),
            Some("0000111111112222".to_owned())
        );
        assert_eq!(normalize_code("ABCD"), None);
        assert_eq!(normalize_code("ABCD-EFGH-JKMN-PQRSU"), None);
        assert_eq!(normalize_code("ABCD-EFGH-JKMN-PQR!"), None);
        assert_eq!(normalize_code("ABCD-EFGH-JKMN-PQRS-T"), None);
        assert_eq!(code_hash(&normalized).len(), 32);
    }

    #[test]
    fn money_and_dates_format() {
        assert_eq!(format_money(1_300_050), "13,000.50");
        assert_eq!(format_money(5), "0.05");
        assert_eq!(format_money(100_000_000), "1,000,000.00");
        assert_eq!(format_money(-12_345), "-123.45");
        assert_eq!(
            format_date(NaiveDate::from_ymd_opt(2026, 1, 9).unwrap()),
            "09/01/2026"
        );
        assert_eq!(nationality_name("EGY", Language::En), "Egyptian");
        assert_eq!(nationality_name("XYZ", Language::Ar), "XYZ");
    }

    #[test]
    fn placeholders_are_filled_in_the_letter_language() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let ar = placeholder_values(
            &request(LetterType::SalaryCertificate, Language::Ar),
            &facts(),
            ("شركة المثال", "Example Co"),
            day,
        );
        assert_eq!(ar["employee.name"], "سارة أحمد");
        assert_eq!(ar["employee.honorific"], "السيدة");
        assert_eq!(ar["salary.total"], "13,000.50");
        assert_eq!(ar["company.name"], "شركة المثال");
        assert_eq!(ar["employee.service_end"], "تاريخه");
        let mut no_addressee = request(LetterType::Experience, Language::En);
        no_addressee.addressee = None;
        let mut without_contract = facts();
        without_contract.contract = None;
        let en = placeholder_values(
            &no_addressee,
            &without_contract,
            ("شركة المثال", "Example Co"),
            day,
        );
        assert_eq!(en["letter.addressee"], "To whom it may concern");
        assert_eq!(en["salary.total"], "—");
        assert_eq!(en["employee.nationality"], "Saudi");
        // Every placeholder has a value (the gender switch is resolved, not looked up).
        for (key, _) in crate::templates::PLACEHOLDERS {
            if !key.starts_with(crate::templates::GENDER_PREFIX) {
                assert!(en.contains_key(key), "{key}");
            }
        }
    }

    /// T-0140 (UAT L11): an Arabic letter follows the employee's gender in every default type.
    #[test]
    fn arabic_letters_follow_the_gender() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let body = |letter_type: LetterType, gender: &str| {
            let mut facts = facts();
            facts.gender = gender.to_owned();
            let request = request(letter_type, Language::Ar);
            let values = placeholder_values(&request, &facts, ("ش", "C"), day);
            let (_, text) = crate::templates::default_template(letter_type, Language::Ar);
            crate::templates::fill(text, |key| resolve(key, &values))
        };
        let woman = body(LetterType::Experience, "FEMALE");
        assert!(woman.contains("السيدة"), "{woman}");
        assert!(woman.contains("سعودية الجنسية"), "{woman}");
        assert!(woman.contains("قد عملت لديها"), "{woman}");
        assert!(woman.contains("وقد كانت طوال فترة عملها"), "{woman}");
        assert!(woman.contains("على طلبها"), "{woman}");
        let man = body(LetterType::Experience, "MALE");
        assert!(man.contains("سعودي الجنسية"), "{man}");
        assert!(man.contains("قد عمل لديها"), "{man}");
        assert!(man.contains("على طلبه"), "{man}");
        for letter_type in LetterType::ALL {
            let woman = body(letter_type, "FEMALE");
            assert!(!woman.contains("{{"), "{letter_type:?}: {woman}");
            // Whole words: the feminine form often contains the masculine one.
            let words: Vec<&str> = woman.split(|c: char| !c.is_alphabetic()).collect();
            for masculine in ["يعمل", "عمله", "طلبه", "راتبه", "منحه", "يزال"]
            {
                assert!(
                    !words.contains(&masculine),
                    "{letter_type:?} has {masculine}"
                );
            }
        }
        // A gender switch is a known token; a malformed one is not.
        assert!(
            crate::templates::unknown_placeholders("{{gender:يعمل|تعمل}} {{gender:|ة}}").is_empty()
        );
        assert_eq!(
            crate::templates::unknown_placeholders("{{gender:a}} {{gender:a|b|c}}").len(),
            2
        );
    }

    #[test]
    fn every_default_letter_renders_in_both_languages() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        for letter_type in LetterType::ALL {
            for language in Language::ALL {
                let request = request(letter_type, language);
                let company = ("شركة المثال للتجارة", "Example Trading Co");
                let values = placeholder_values(&request, &facts(), company, day);
                let code = new_code().unwrap();
                let url = verify_url("https://app.example.test/", &code);
                let inputs = layout_inputs(
                    &request,
                    &template(letter_type, language),
                    &values,
                    company,
                    day,
                    &code,
                    &url,
                )
                .unwrap();
                assert_eq!(inputs["reference"], "HR-ABCDEF12");
                // T-0176: the built-in letters send exactly the inputs they sent before (no
                // header, footer or watermark), so their page is laid out as before.
                let mut keys: Vec<&str> = inputs
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str)
                    .collect();
                keys.sort_unstable();
                assert_eq!(
                    keys,
                    [
                        "code",
                        "company",
                        "date",
                        "date_label",
                        "lang",
                        "paragraphs",
                        "qr",
                        "ref_label",
                        "reference",
                        "sign",
                        "title",
                        "verify_label",
                        "verify_url",
                    ]
                );
                assert_eq!(inputs["date"], "12/12/2026");
                let pdf = documents::render_pdf(LAYOUT, &inputs)
                    .unwrap_or_else(|e| panic!("{letter_type:?} {language:?}: {e:?}"));
                assert!(pdf.starts_with(b"%PDF-"));
            }
        }
    }

    /// Manual look at the output: `cargo test -p letters write_sample_pdfs -- --ignored` writes
    /// `datropix-letter-sample-{ar,en}.pdf` to the system temp directory.
    #[test]
    #[ignore = "writes files; run by hand to look at the PDFs"]
    fn write_sample_pdfs() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        for (language, name) in [(Language::Ar, "ar"), (Language::En, "en")] {
            let request = request(LetterType::SalaryCertificate, language);
            let company = ("شركة المثال للتجارة", "Example Trading Co");
            let values = placeholder_values(&request, &facts(), company, day);
            let code = new_code().unwrap();
            let url = verify_url("https://app.example.test", &code);
            let inputs = layout_inputs(
                &request,
                &template(LetterType::SalaryCertificate, language),
                &values,
                company,
                day,
                &code,
                &url,
            )
            .unwrap();
            let pdf = documents::render_pdf(LAYOUT, &inputs).unwrap();
            let path = std::env::temp_dir().join(format!("datropix-letter-sample-{name}.pdf"));
            std::fs::write(path, pdf).unwrap();
        }
    }

    #[test]
    fn the_verify_url_joins_cleanly() {
        assert_eq!(
            verify_url("https://x.test/", "AAAA-BBBB-CCCC-DDDD"),
            "https://x.test/verify/AAAA-BBBB-CCCC-DDDD"
        );
    }
}
