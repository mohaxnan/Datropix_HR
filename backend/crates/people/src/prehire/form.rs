//! What a new hire fills himself: the company's choice of fields (from a fixed catalogue) and its
//! list of papers to upload (`prehire_form_fields`, `prehire_paper_types`, migration 0090). A
//! company that has saved nothing gets [`default_fields`] and no paper.
//!
//! Read and changed with `people.employee.write` over the whole company (the right that owns
//! drafts). The change replaces the whole form and is audited (codes and counts, never a name).

use std::collections::BTreeSet;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;

use crate::common::{Check, field_error, query_failed, write_failed};
use crate::{Ctx, EMPLOYEE_WRITE};

pub const FORM_UPDATE: Action = Action::new("people.prehire_form.update");

/// At most this many papers on the company's list.
pub const MAX_PAPERS: usize = 30;

/// A part of the file the new hire may be asked to fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrehireSection {
    /// Names, nationality, gender, birth date, identity numbers, mobile, personal e-mail.
    Personal,
    /// National address and the address in the home country.
    Address,
    /// The salary account (IBAN).
    Bank,
    EmergencyContacts,
    Dependants,
    /// Education and professional licences.
    Education,
    /// The papers of the company's list.
    Papers,
}

impl PrehireSection {
    /// The `prehire_spaces.sections` value.
    pub const fn db_value(self) -> &'static str {
        match self {
            PrehireSection::Personal => "PERSONAL",
            PrehireSection::Address => "ADDRESS",
            PrehireSection::Bank => "BANK",
            PrehireSection::EmergencyContacts => "EMERGENCY_CONTACTS",
            PrehireSection::Dependants => "DEPENDANTS",
            PrehireSection::Education => "EDUCATION",
            PrehireSection::Papers => "PAPERS",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        ALL_SECTIONS
            .into_iter()
            .find(|section| section.db_value() == value)
    }
}

pub const ALL_SECTIONS: [PrehireSection; 7] = [
    PrehireSection::Personal,
    PrehireSection::Address,
    PrehireSection::Bank,
    PrehireSection::EmergencyContacts,
    PrehireSection::Dependants,
    PrehireSection::Education,
    PrehireSection::Papers,
];

/// Every field a new hire can be asked for, with its section; the order of the form. Each code is
/// a field of [`super::PrehireData`] (a test keeps the two in step).
pub const CATALOGUE: [(&str, PrehireSection); 22] = [
    ("first_name_ar", PrehireSection::Personal),
    ("second_name_ar", PrehireSection::Personal),
    ("third_name_ar", PrehireSection::Personal),
    ("family_name_ar", PrehireSection::Personal),
    ("first_name_en", PrehireSection::Personal),
    ("second_name_en", PrehireSection::Personal),
    ("third_name_en", PrehireSection::Personal),
    ("family_name_en", PrehireSection::Personal),
    ("nationality", PrehireSection::Personal),
    ("gender", PrehireSection::Personal),
    ("birth_date", PrehireSection::Personal),
    ("national_id", PrehireSection::Personal),
    ("iqama_number", PrehireSection::Personal),
    ("passport_number", PrehireSection::Personal),
    ("mobile", PrehireSection::Personal),
    ("personal_email", PrehireSection::Personal),
    ("national_address", PrehireSection::Address),
    ("home_country_address", PrehireSection::Address),
    ("iban", PrehireSection::Bank),
    ("emergency_contacts", PrehireSection::EmergencyContacts),
    ("dependants", PrehireSection::Dependants),
    ("qualifications", PrehireSection::Education),
];

/// Required in the built-in form (a company that has saved nothing).
const DEFAULT_REQUIRED: [&str; 7] = [
    "first_name_ar",
    "family_name_ar",
    "first_name_en",
    "family_name_en",
    "nationality",
    "gender",
    "birth_date",
];

/// The section of a catalogue code; `None` for a code that is not in the catalogue.
pub fn section_of(code: &str) -> Option<PrehireSection> {
    CATALOGUE
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, section)| *section)
}

/// One field of the form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehireFormField {
    /// A catalogue code (`first_name_ar`, `iban`, `emergency_contacts`, ...): the name of the
    /// field in the submission.
    pub code: String,
    pub section: PrehireSection,
    /// The new hire cannot send his file without it.
    pub required: bool,
}

/// One paper on the company's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehirePaperType {
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    /// The new hire cannot send his file without at least one checked file of it.
    pub required: bool,
}

/// The company's form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehireForm {
    /// In catalogue order.
    pub fields: Vec<PrehireFormField>,
    /// In the company's order.
    pub papers: Vec<PrehirePaperType>,
    /// True while the company has saved nothing: these are the built-in fields.
    pub built_in: bool,
}

/// One field of a new form.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehireFormFieldInput {
    /// A catalogue code; 400 `fields[i].code` UNKNOWN otherwise, DUPLICATE when listed twice.
    pub code: String,
    pub required: bool,
}

/// Full replace of the company's form. A field that is not listed is not asked.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehireFormInput {
    /// At least one.
    pub fields: Vec<PrehireFormFieldInput>,
    /// At most 30, in this order.
    pub papers: Vec<PrehirePaperType>,
}

/// The built-in form: every field, names, nationality, gender and birth date required.
pub fn default_fields() -> Vec<PrehireFormField> {
    CATALOGUE
        .iter()
        .map(|(code, section)| PrehireFormField {
            code: (*code).to_owned(),
            section: *section,
            required: DEFAULT_REQUIRED.contains(code),
        })
        .collect()
}

/// Needs `people.employee.write`.
pub async fn get(ctx: &Ctx<'_>) -> Result<PrehireForm, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let form = read(&mut tx).await?;
    tx.commit().await?;
    Ok(form)
}

/// Needs `people.employee.write`. Replaces the whole form; open spaces keep the copy they got.
/// Audited.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &PrehireFormInput,
) -> Result<PrehireForm, AppError> {
    const CLEAR_FIELDS: &str = "DELETE FROM prehire_form_fields WHERE tenant_id = $1";
    const CLEAR_PAPERS: &str = "DELETE FROM prehire_paper_types WHERE tenant_id = $1";
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let (fields, papers) = validate(input)?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    for clear in [sqlx::query(CLEAR_FIELDS), sqlx::query(CLEAR_PAPERS)] {
        clear
            .bind(tenant)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("clear pre-hire form"))?;
    }
    for field in &fields {
        sqlx::query(
            "INSERT INTO prehire_form_fields (tenant_id, code, required) VALUES ($1, $2, $3)",
        )
        .bind(tenant)
        .bind(&field.code)
        .bind(field.required)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("write pre-hire form field", &[]))?;
    }
    for (order, paper) in (1_i32..).zip(&papers) {
        sqlx::query(
            "INSERT INTO prehire_paper_types (tenant_id, name_ar, name_en, required, sort_order) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(tenant)
        .bind(&paper.name_ar)
        .bind(&paper.name_en)
        .bind(paper.required)
        .bind(order)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("write pre-hire paper type", &[]))?;
    }
    let after = json!({
        "fields": fields.iter().map(|field| &field.code).collect::<Vec<_>>(),
        "required": fields.iter().filter(|field| field.required).map(|field| &field.code).collect::<Vec<_>>(),
        "papers": papers.len(),
    });
    audit::record(
        &mut tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: FORM_UPDATE,
            entity_type: "prehire_form",
            entity_id: None,
            before: None,
            after: Some(after),
        },
    )
    .await?;
    let form = read(&mut tx).await?;
    tx.commit().await?;
    Ok(form)
}

/// The company's form in the transaction's tenant (built-in fields when nothing is saved).
pub(crate) async fn read(tx: &mut TenantTx) -> Result<PrehireForm, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows: Vec<(String, bool)> =
        sqlx::query_as("SELECT code, required FROM prehire_form_fields WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read pre-hire form"))?;
    let built_in = rows.is_empty();
    let fields = if built_in {
        default_fields()
    } else {
        // Catalogue order; a stored code this release does not know is left out.
        CATALOGUE
            .iter()
            .filter_map(|(code, section)| {
                rows.iter()
                    .find(|(stored, _)| stored == code)
                    .map(|(_, required)| PrehireFormField {
                        code: (*code).to_owned(),
                        section: *section,
                        required: *required,
                    })
            })
            .collect()
    };
    let papers = sqlx::query(
        "SELECT name_ar, name_en, required FROM prehire_paper_types WHERE tenant_id = $1 \
         ORDER BY sort_order, id",
    )
    .bind(tenant)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read pre-hire paper types"))?
    .iter()
    .map(|row| {
        Ok(PrehirePaperType {
            name_ar: row.try_get("name_ar")?,
            name_en: row.try_get("name_en")?,
            required: row.try_get("required")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()
    .map_err(query_failed("decode pre-hire paper type"))?;
    Ok(PrehireForm {
        fields,
        papers,
        built_in,
    })
}

fn validate(
    input: &PrehireFormInput,
) -> Result<(Vec<PrehireFormFieldInput>, Vec<PrehirePaperType>), AppError> {
    let mut check = Check::default();
    if input.fields.is_empty() {
        check.fail("fields", "REQUIRED");
    }
    let mut seen = BTreeSet::new();
    for (index, field) in input.fields.iter().enumerate() {
        if section_of(&field.code).is_none() {
            check.fail(&format!("fields[{index}].code"), "UNKNOWN");
        } else if !seen.insert(field.code.as_str()) {
            check.fail(&format!("fields[{index}].code"), "DUPLICATE");
        }
    }
    if input.papers.len() > MAX_PAPERS {
        return Err(AppError::validation(vec![field_error(
            "papers", "TOO_MANY",
        )]));
    }
    let papers = input
        .papers
        .iter()
        .enumerate()
        .map(|(index, paper)| PrehirePaperType {
            name_ar: check.text(&format!("papers[{index}].name_ar"), &paper.name_ar, 200),
            name_en: check.text(&format!("papers[{index}].name_en"), &paper.name_en, 200),
            required: paper.required,
        })
        .collect();
    check.finish()?;
    Ok((input.fields.clone(), papers))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|detail| (detail.field, detail.code))
            .collect()
    }

    #[test]
    fn every_catalogue_code_is_once_and_every_section_but_papers_has_a_field() {
        let codes: BTreeSet<&str> = CATALOGUE.iter().map(|(code, _)| *code).collect();
        assert_eq!(codes.len(), CATALOGUE.len());
        for section in ALL_SECTIONS {
            let has = CATALOGUE.iter().any(|(_, of)| *of == section);
            assert_eq!(has, section != PrehireSection::Papers, "{section:?}");
            assert_eq!(PrehireSection::from_db(section.db_value()), Some(section));
        }
        assert_eq!(PrehireSection::from_db("OTHER"), None);
    }

    #[test]
    fn the_built_in_form_asks_everything_and_requires_the_names() {
        let fields = default_fields();
        assert_eq!(fields.len(), CATALOGUE.len());
        let required: Vec<&str> = fields
            .iter()
            .filter(|field| field.required)
            .map(|field| field.code.as_str())
            .collect();
        assert_eq!(required, DEFAULT_REQUIRED);
    }

    #[test]
    fn a_form_is_checked_field_by_field() {
        let input = PrehireFormInput {
            fields: vec![
                PrehireFormFieldInput {
                    code: "iban".into(),
                    required: true,
                },
                PrehireFormFieldInput {
                    code: "salary".into(),
                    required: false,
                },
                PrehireFormFieldInput {
                    code: "iban".into(),
                    required: false,
                },
            ],
            papers: vec![PrehirePaperType {
                name_ar: " ".into(),
                name_en: "Degree".into(),
                required: true,
            }],
        };
        assert_eq!(
            codes(validate(&input).unwrap_err()),
            [
                ("fields[1].code".to_owned(), "UNKNOWN".to_owned()),
                ("fields[2].code".to_owned(), "DUPLICATE".to_owned()),
                ("papers[0].name_ar".to_owned(), "INVALID_VALUE".to_owned()),
            ]
        );
        let empty = PrehireFormInput {
            fields: vec![],
            papers: vec![],
        };
        assert_eq!(
            codes(validate(&empty).unwrap_err()),
            [("fields".to_owned(), "REQUIRED".to_owned())]
        );
    }
}
