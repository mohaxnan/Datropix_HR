//! The merge fields of a company's own letters (card T-0176, rules L3, L6, L7): ONE list, data in
//! code, served by the API. Every field has a class that says what kind of data it prints; the
//! protected classes (`PAY`, `ID`, `PERSONAL`) decide who besides the employee may open a letter
//! ([`crate::classes`]).
//!
//! - A date field has three forms: `{{x}}` (the kind's date style), `{{x.gregorian}}` and
//!   `{{x.hijri}}` (Umm al-Qura, `kernel::dates::to_hijri`; outside its range the Gregorian date).
//! - `{{request.<key>}}` prints the answer to one of the kind's own request questions.
//! - `{{gender:masculine|feminine}}` picks the wording by the employee's gender.
//!
//! Text and values stay plain text: [`crate::templates::fill`] replaces each token once and the
//! result reaches the Typst layout as a string input, so nothing a company or an employee writes
//! can run.
//!
//! The five built-in letters still validate against [`crate::templates::PLACEHOLDERS`] (their issue
//! path fills exactly those keys); every key of that list is in this catalog too.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::render::format_date;
use crate::templates::{gender_forms, tokens};
use crate::{FieldError, Language, field_error};

/// What kind of data a merge field prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlaceholderClass {
    /// Names, code, nationality, job, employment dates, contract type.
    Employee,
    /// Salary figures: besides the employee, only readers with the pay right.
    Pay,
    /// Identity numbers: besides the employee, only readers of personal data.
    Id,
    /// Personal data such as the birth date: besides the employee, only readers of personal data.
    Personal,
    /// The employee's legal entity.
    Company,
    /// The letter itself: date, reference, addressee, purpose.
    Letter,
    /// An answer given with the request.
    Request,
}

impl PlaceholderClass {
    pub const fn code(self) -> &'static str {
        match self {
            PlaceholderClass::Employee => "EMPLOYEE",
            PlaceholderClass::Pay => "PAY",
            PlaceholderClass::Id => "ID",
            PlaceholderClass::Personal => "PERSONAL",
            PlaceholderClass::Company => "COMPANY",
            PlaceholderClass::Letter => "LETTER",
            PlaceholderClass::Request => "REQUEST",
        }
    }
}

/// How a date field without a form prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DateStyle {
    /// The company's `display.calendar` setting.
    Company,
    Gregorian,
    Hijri,
    /// Gregorian with the Hijri date in brackets.
    Both,
}

impl DateStyle {
    pub const fn db_value(self) -> &'static str {
        match self {
            DateStyle::Company => "COMPANY",
            DateStyle::Gregorian => "GREGORIAN",
            DateStyle::Hijri => "HIJRI",
            DateStyle::Both => "BOTH",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "COMPANY" => Some(DateStyle::Company),
            "GREGORIAN" => Some(DateStyle::Gregorian),
            "HIJRI" => Some(DateStyle::Hijri),
            "BOTH" => Some(DateStyle::Both),
            _ => None,
        }
    }

    /// The style in force: `COMPANY` follows the company's `display.calendar` value
    /// (`HIJRI_FIRST` → Hijri, `GREGORIAN_FIRST` → Gregorian, `BOTH` → both).
    pub fn in_force(self, company_calendar: &str) -> DateStyle {
        match self {
            DateStyle::Company => match company_calendar {
                "HIJRI_FIRST" => DateStyle::Hijri,
                "GREGORIAN_FIRST" => DateStyle::Gregorian,
                _ => DateStyle::Both,
            },
            style => style,
        }
    }
}

/// One merge field of the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// Written as `{{key}}`.
    pub key: &'static str,
    pub class: PlaceholderClass,
    /// A date: also `{{key.gregorian}}` and `{{key.hijri}}`.
    pub date: bool,
    pub description_ar: &'static str,
    pub description_en: &'static str,
}

const fn field(
    key: &'static str,
    class: PlaceholderClass,
    description_ar: &'static str,
    description_en: &'static str,
) -> Field {
    Field {
        key,
        class,
        date: false,
        description_ar,
        description_en,
    }
}

const fn date(
    key: &'static str,
    class: PlaceholderClass,
    description_ar: &'static str,
    description_en: &'static str,
) -> Field {
    Field {
        key,
        class,
        date: true,
        description_ar,
        description_en,
    }
}

/// Every merge field a company letter may use (the gender switch and the request answers are not
/// rows: see [`is_known`]).
pub const FIELDS: &[Field] = &[
    field(
        "employee.name",
        PlaceholderClass::Employee,
        "الاسم الكامل بلغة الخطاب",
        "Full name in the letter's language",
    ),
    field(
        "employee.name_ar",
        PlaceholderClass::Employee,
        "الاسم الكامل بالعربية",
        "Full Arabic name",
    ),
    field(
        "employee.name_en",
        PlaceholderClass::Employee,
        "الاسم الكامل بالإنجليزية",
        "Full English name",
    ),
    field(
        "employee.code",
        PlaceholderClass::Employee,
        "الرقم الوظيفي",
        "Employee code",
    ),
    field(
        "employee.honorific",
        PlaceholderClass::Employee,
        "السيد / السيدة حسب الجنس",
        "Mr. / Ms. from the gender",
    ),
    field(
        "employee.nationality",
        PlaceholderClass::Employee,
        "الجنسية بلغة الخطاب",
        "Nationality in the letter's language",
    ),
    field(
        "employee.job_title",
        PlaceholderClass::Employee,
        "المسمى الوظيفي بلغة الخطاب",
        "Job title in the letter's language",
    ),
    field(
        "employee.job_title_ar",
        PlaceholderClass::Employee,
        "المسمى الوظيفي بالعربية",
        "Arabic job title",
    ),
    field(
        "employee.job_title_en",
        PlaceholderClass::Employee,
        "المسمى الوظيفي بالإنجليزية",
        "English job title",
    ),
    date(
        "employee.hire_date",
        PlaceholderClass::Employee,
        "تاريخ المباشرة",
        "Hire date",
    ),
    date(
        "employee.service_end",
        PlaceholderClass::Employee,
        "تاريخ نهاية الخدمة، أو «تاريخه» لمن هو على رأس العمل",
        "End of service date, or \"date\" while still employed",
    ),
    field(
        "employee.contract_type",
        PlaceholderClass::Employee,
        "نوع العقد بلغة الخطاب",
        "Contract type in the letter's language",
    ),
    field(
        "salary.basic",
        PlaceholderClass::Pay,
        "الراتب الأساسي بالريال",
        "Basic salary, SAR with 2 decimals",
    ),
    field(
        "salary.housing",
        PlaceholderClass::Pay,
        "بدل السكن بالريال",
        "Housing allowance, SAR with 2 decimals",
    ),
    field(
        "salary.other",
        PlaceholderClass::Pay,
        "البدلات الأخرى بالريال",
        "Other allowances, SAR with 2 decimals",
    ),
    field(
        "salary.total",
        PlaceholderClass::Pay,
        "إجمالي الراتب بالريال",
        "Basic + housing + other, SAR with 2 decimals",
    ),
    field(
        "company.name",
        PlaceholderClass::Company,
        "اسم المنشأة بلغة الخطاب",
        "Name of the employee's legal entity in the letter's language",
    ),
    field(
        "company.name_ar",
        PlaceholderClass::Company,
        "اسم المنشأة بالعربية",
        "Arabic name of the employee's legal entity",
    ),
    field(
        "company.name_en",
        PlaceholderClass::Company,
        "اسم المنشأة بالإنجليزية",
        "English name of the employee's legal entity",
    ),
    field(
        "letter.addressee",
        PlaceholderClass::Letter,
        "الجهة الموجه إليها الخطاب («من يهمه الأمر» إن لم تُذكر)",
        "The addressee given in the request (To whom it may concern when empty)",
    ),
    field(
        "letter.purpose",
        PlaceholderClass::Letter,
        "الغرض المذكور في الطلب",
        "The purpose given in the request",
    ),
    date(
        "letter.date",
        PlaceholderClass::Letter,
        "تاريخ إصدار الخطاب",
        "Issue date",
    ),
    field(
        "letter.reference",
        PlaceholderClass::Letter,
        "رقم الخطاب المطبوع عليه",
        "The reference printed on the letter",
    ),
];

/// Prefix of a request answer token: `{{request.<key>}}`.
pub const REQUEST_PREFIX: &str = "request.";
const GREGORIAN_FORM: &str = ".gregorian";
const HIJRI_FORM: &str = ".hijri";

/// The catalog row of `key`, also for a date form (`x.gregorian`, `x.hijri`).
pub fn field_of(key: &str) -> Option<&'static Field> {
    if let Some(found) = FIELDS.iter().find(|field| field.key == key) {
        return Some(found);
    }
    let base = key
        .strip_suffix(GREGORIAN_FORM)
        .or_else(|| key.strip_suffix(HIJRI_FORM))?;
    FIELDS.iter().find(|field| field.date && field.key == base)
}

/// The class of a token; `None` for the gender switch and for an unknown token.
pub fn class_of(key: &str) -> Option<PlaceholderClass> {
    if key.starts_with(REQUEST_PREFIX) {
        return Some(PlaceholderClass::Request);
    }
    field_of(key).map(|field| field.class)
}

/// May a company letter whose kind asks the questions `answer_keys` use `{{key}}`?
pub fn is_known(key: &str, answer_keys: &[&str]) -> bool {
    if gender_forms(key).is_some() {
        return true;
    }
    match key.strip_prefix(REQUEST_PREFIX) {
        Some(answer) => answer_keys.contains(&answer),
        None => field_of(key).is_some(),
    }
}

/// The tokens of `text` a company letter may not use, in order, each once.
pub fn unknown(text: &str, answer_keys: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in tokens(text) {
        if !is_known(&key, answer_keys) && !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

/// The classes of the fields `text` prints.
pub fn classes_in(text: &str) -> BTreeSet<PlaceholderClass> {
    tokens(text)
        .iter()
        .filter_map(|key| class_of(key))
        .collect()
}

/// The request answer keys `text` prints.
pub fn answers_in(text: &str) -> BTreeSet<String> {
    tokens(text)
        .iter()
        .filter_map(|key| key.strip_prefix(REQUEST_PREFIX).map(str::to_owned))
        .collect()
}

/// One field error per text part with a token outside the catalog (`UNKNOWN_PLACEHOLDER`).
pub fn check_texts(parts: &[(&str, &str)], answer_keys: &[&str]) -> Vec<FieldError> {
    parts
        .iter()
        .filter(|(_, text)| !unknown(text, answer_keys).is_empty())
        .map(|(name, _)| field_error(*name, "UNKNOWN_PLACEHOLDER"))
        .collect()
}

// --- dates --------------------------------------------------------------------------------------

/// `DD/MM/YYYY هـ` (Arabic) or `DD/MM/YYYY AH`; `None` outside the Umm al-Qura range. Western
/// digits (T-0012 decision 3).
pub fn format_hijri(day: NaiveDate, language: Language) -> Option<String> {
    let hijri = kernel::dates::to_hijri(day)?;
    let mark = match language {
        Language::Ar => "هـ",
        Language::En => "AH",
    };
    Some(format!(
        "{:02}/{:02}/{:04} {mark}",
        hijri.day(),
        hijri.month(),
        hijri.year()
    ))
}

/// `day` in `style` (never [`DateStyle::Company`]: resolve it first with
/// [`DateStyle::in_force`]). A day without a Hijri form prints Gregorian only.
pub fn format_styled(day: NaiveDate, style: DateStyle, language: Language) -> String {
    let gregorian = format_date(day);
    let Some(hijri) = format_hijri(day, language) else {
        return gregorian;
    };
    match style {
        DateStyle::Gregorian => gregorian,
        DateStyle::Hijri => hijri,
        DateStyle::Both | DateStyle::Company => format!("{gregorian} ({hijri})"),
    }
}

/// Adds the three forms of the date field `key` to `values`. `day = None` prints `missing` in all
/// three (the service end of someone still employed).
pub fn insert_date(
    values: &mut HashMap<String, String>,
    key: &str,
    day: Option<NaiveDate>,
    missing: &str,
    style: DateStyle,
    language: Language,
) {
    let (plain, gregorian, hijri) = match day {
        Some(day) => (
            format_styled(day, style, language),
            format_date(day),
            format_hijri(day, language).unwrap_or_else(|| format_date(day)),
        ),
        None => (missing.to_owned(), missing.to_owned(), missing.to_owned()),
    };
    values.insert(key.to_owned(), plain);
    values.insert(format!("{key}{GREGORIAN_FORM}"), gregorian);
    values.insert(format!("{key}{HIJRI_FORM}"), hijri);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates::PLACEHOLDERS;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn the_catalog_is_one_list_without_repeats_and_covers_the_built_in_placeholders() {
        let mut keys: Vec<&str> = FIELDS.iter().map(|field| field.key).collect();
        keys.sort_unstable();
        let before = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), before);
        for (key, _) in PLACEHOLDERS {
            assert!(is_known(key, &[]) || key.starts_with("gender:"), "{key}");
        }
        for field in FIELDS {
            assert!(!field.description_ar.is_empty() && !field.description_en.is_empty());
            // No field of the catalog can be mistaken for a request answer.
            assert!(!field.key.starts_with(REQUEST_PREFIX));
        }
    }

    #[test]
    fn classes_follow_the_field() {
        assert_eq!(class_of("salary.total"), Some(PlaceholderClass::Pay));
        assert_eq!(class_of("employee.name"), Some(PlaceholderClass::Employee));
        assert_eq!(
            class_of("employee.hire_date.hijri"),
            Some(PlaceholderClass::Employee)
        );
        assert_eq!(class_of("request.course"), Some(PlaceholderClass::Request));
        assert_eq!(class_of("gender:a|b"), None);
        assert_eq!(class_of("nope"), None);
        assert_eq!(
            classes_in("{{employee.name}} {{ salary.basic }} {{request.course}} {{letter.date}}"),
            BTreeSet::from([
                PlaceholderClass::Employee,
                PlaceholderClass::Pay,
                PlaceholderClass::Letter,
                PlaceholderClass::Request,
            ])
        );
    }

    #[test]
    fn only_date_fields_have_date_forms_and_only_the_kinds_questions_are_answers() {
        assert!(is_known("letter.date.gregorian", &[]));
        assert!(is_known("employee.service_end.hijri", &[]));
        assert!(!is_known("employee.name.hijri", &[]));
        assert!(!is_known("letter.date.julian", &[]));
        assert!(is_known("request.course", &["course"]));
        assert!(!is_known("request.course", &[]));
        assert!(!is_known("request.", &["course"]));
        assert!(is_known("gender:يعمل|تعمل", &[]));
        assert_eq!(
            unknown(
                "{{employee.name}} {{nope}} {{request.x}} {{nope}} {{open",
                &["course"]
            ),
            vec!["nope", "request.x", "{{"]
        );
        assert_eq!(
            answers_in("{{request.course}} {{request.city}} {{employee.name}}"),
            BTreeSet::from(["course".to_owned(), "city".to_owned()])
        );
        let problems = check_texts(
            &[("title", "{{employee.name}}"), ("body", "{{salary}}")],
            &[],
        );
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].field, "body");
        assert_eq!(problems[0].code, "UNKNOWN_PLACEHOLDER");
    }

    #[test]
    fn dates_print_in_three_forms_and_fall_back_to_gregorian_out_of_range() {
        let d = day(2026, 12, 3);
        assert_eq!(
            format_hijri(d, Language::Ar).as_deref(),
            Some("23/06/1448 هـ")
        );
        assert_eq!(
            format_hijri(d, Language::En).as_deref(),
            Some("23/06/1448 AH")
        );
        assert_eq!(
            format_styled(d, DateStyle::Gregorian, Language::En),
            "03/12/2026"
        );
        assert_eq!(
            format_styled(d, DateStyle::Hijri, Language::En),
            "23/06/1448 AH"
        );
        assert_eq!(
            format_styled(d, DateStyle::Both, Language::Ar),
            "03/12/2026 (23/06/1448 هـ)"
        );
        // Before the Umm al-Qura table: Gregorian whatever the style.
        let old = day(1850, 1, 1);
        assert_eq!(format_hijri(old, Language::En), None);
        assert_eq!(
            format_styled(old, DateStyle::Hijri, Language::En),
            "01/01/1850"
        );
        let mut values = HashMap::new();
        insert_date(
            &mut values,
            "letter.date",
            Some(d),
            "-",
            DateStyle::Hijri,
            Language::En,
        );
        assert_eq!(values["letter.date"], "23/06/1448 AH");
        assert_eq!(values["letter.date.gregorian"], "03/12/2026");
        assert_eq!(values["letter.date.hijri"], "23/06/1448 AH");
        insert_date(
            &mut values,
            "employee.service_end",
            None,
            "date",
            DateStyle::Both,
            Language::En,
        );
        assert_eq!(values["employee.service_end.hijri"], "date");
    }

    #[test]
    fn the_company_style_follows_the_calendar_setting() {
        assert_eq!(DateStyle::Company.in_force("HIJRI_FIRST"), DateStyle::Hijri);
        assert_eq!(
            DateStyle::Company.in_force("GREGORIAN_FIRST"),
            DateStyle::Gregorian
        );
        assert_eq!(DateStyle::Company.in_force("BOTH"), DateStyle::Both);
        assert_eq!(
            DateStyle::Gregorian.in_force("HIJRI_FIRST"),
            DateStyle::Gregorian
        );
        for style in [
            DateStyle::Company,
            DateStyle::Gregorian,
            DateStyle::Hijri,
            DateStyle::Both,
        ] {
            assert_eq!(DateStyle::from_db(style.db_value()), Some(style));
        }
    }
}
