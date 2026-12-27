//! What the new hire enters: one value per catalogue field ([`super::form::CATALOGUE`]), all
//! optional, checked with the same rules as the employee file (names and numbers as when an
//! employee is entered; address, emergency contacts, dependants and qualifications by their own
//! modules). A field that is not on his form is refused; nothing here reaches the file.

use std::collections::BTreeSet;

use db::TenantTx;
use kernel::{AppError, FieldError, RecordedDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::{
    Check, compact_upper, email_form, field_error, is_country, is_email, is_iqama, is_mobile,
    is_national_id, is_passport, is_saudi_iban, today, trimmed,
};
use crate::dependants::{self, DependantInput};
use crate::emergency::{self, EmergencyContactInput};
use crate::employees::Gender;
use crate::home::{self, EmployeeHomeInput, HomeCountryAddress, NationalAddress};
use crate::qualifications::{self, QualificationInput};

/// The submission as JSON, at most this long.
pub const MAX_BYTES: usize = 48 * 1024;
pub const MAX_EMERGENCY_CONTACTS: usize = 5;
pub const MAX_DEPENDANTS: usize = 20;
pub const MAX_QUALIFICATIONS: usize = 20;

/// What the new hire entered so far. Every field is optional until he sends it; the names are the
/// catalogue codes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehireData {
    pub first_name_ar: Option<String>,
    pub second_name_ar: Option<String>,
    pub third_name_ar: Option<String>,
    pub family_name_ar: Option<String>,
    pub first_name_en: Option<String>,
    pub second_name_en: Option<String>,
    pub third_name_en: Option<String>,
    pub family_name_en: Option<String>,
    /// ISO 3166-1 alpha-3.
    pub nationality: Option<String>,
    pub gender: Option<Gender>,
    pub birth_date: Option<RecordedDate>,
    /// 10 digits starting with 1.
    pub national_id: Option<String>,
    /// 10 digits starting with 2.
    pub iqama_number: Option<String>,
    pub passport_number: Option<String>,
    pub mobile: Option<String>,
    pub personal_email: Option<String>,
    pub national_address: Option<NationalAddress>,
    pub home_country_address: Option<HomeCountryAddress>,
    /// Saudi IBAN (SA + 22 digits).
    pub iban: Option<String>,
    /// At most 5.
    pub emergency_contacts: Option<Vec<EmergencyContactInput>>,
    /// At most 20.
    pub dependants: Option<Vec<DependantInput>>,
    /// At most 20.
    pub qualifications: Option<Vec<QualificationInput>>,
}

/// The codes of the fields that hold a value (an empty text or list holds none).
pub(crate) fn filled_codes(data: &PrehireData) -> Result<BTreeSet<String>, AppError> {
    let Value::Object(object) = serde_json::to_value(data).map_err(|_| AppError::internal())?
    else {
        return Err(AppError::internal());
    };
    Ok(object
        .into_iter()
        .filter(|(_, value)| match value {
            Value::Null => false,
            Value::String(text) => !text.trim().is_empty(),
            Value::Array(items) => !items.is_empty(),
            _ => true,
        })
        .map(|(code, _)| code)
        .collect())
}

/// The codes whose value differs between `before` and `after` (for the audit: names only).
pub(crate) fn changed_codes(
    before: &PrehireData,
    after: &PrehireData,
) -> Result<BTreeSet<String>, AppError> {
    let object = |data: &PrehireData| match serde_json::to_value(data) {
        Ok(Value::Object(object)) => Ok(object),
        _ => Err(AppError::internal()),
    };
    let (before, after) = (object(before)?, object(after)?);
    Ok(after
        .into_iter()
        .filter(|(code, value)| before.get(code) != Some(value))
        .map(|(code, _)| code)
        .collect())
}

/// `base` with the fields named in `codes` taken from `from` (empty there = empty here).
pub(crate) fn overlay(
    base: &PrehireData,
    from: &PrehireData,
    codes: &[&str],
) -> Result<PrehireData, AppError> {
    let object = |data: &PrehireData| match serde_json::to_value(data) {
        Ok(Value::Object(object)) => Ok(object),
        _ => Err(AppError::internal()),
    };
    let (mut merged, from) = (object(base)?, object(from)?);
    for code in codes {
        let value = from.get(*code).cloned().unwrap_or(Value::Null);
        merged.insert((*code).to_owned(), value);
    }
    serde_json::from_value(Value::Object(merged)).map_err(|_| AppError::internal())
}

/// Only the fields named in `codes`; every other field empty.
pub(crate) fn only(data: &PrehireData, codes: &[&str]) -> Result<PrehireData, AppError> {
    overlay(&PrehireData::default(), data, codes)
}

/// The data as stored: every field on `form_codes` checked and normalised, every other field
/// refused (`<code>` NOT_ON_FORM). Field errors of a list carry its index
/// (`emergency_contacts[0].phone`).
pub(crate) async fn validate(
    tx: &mut TenantTx,
    data: &PrehireData,
    form_codes: &[String],
) -> Result<PrehireData, AppError> {
    let mut problems: Vec<FieldError> = Vec::new();
    for code in filled_codes(data)? {
        if !form_codes.contains(&code) {
            problems.push(field_error(code, "NOT_ON_FORM"));
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut check = Check::default();
    let digits = |value: &str| value.trim().to_owned();
    let name = |check: &mut Check, field: &str, value: &Option<String>| {
        check.opt_text(field, &filled(value), 100)
    };
    let mut clean = PrehireData {
        first_name_ar: name(&mut check, "first_name_ar", &data.first_name_ar),
        second_name_ar: name(&mut check, "second_name_ar", &data.second_name_ar),
        third_name_ar: name(&mut check, "third_name_ar", &data.third_name_ar),
        family_name_ar: name(&mut check, "family_name_ar", &data.family_name_ar),
        first_name_en: name(&mut check, "first_name_en", &data.first_name_en),
        second_name_en: name(&mut check, "second_name_en", &data.second_name_en),
        third_name_en: name(&mut check, "third_name_en", &data.third_name_en),
        family_name_en: name(&mut check, "family_name_en", &data.family_name_en),
        nationality: check.opt_format(
            "nationality",
            &filled(&data.nationality),
            trimmed,
            is_country,
        ),
        gender: data.gender,
        birth_date: data.birth_date,
        national_id: check.opt_format(
            "national_id",
            &filled(&data.national_id),
            digits,
            is_national_id,
        ),
        iqama_number: check.opt_format(
            "iqama_number",
            &filled(&data.iqama_number),
            digits,
            is_iqama,
        ),
        passport_number: check.opt_format(
            "passport_number",
            &filled(&data.passport_number),
            compact_upper,
            is_passport,
        ),
        mobile: check.opt_format("mobile", &filled(&data.mobile), compact_upper, is_mobile),
        personal_email: check.opt_format(
            "personal_email",
            &filled(&data.personal_email),
            email_form,
            is_email,
        ),
        national_address: None,
        home_country_address: None,
        iban: check.opt_format("iban", &filled(&data.iban), compact_upper, is_saudi_iban),
        emergency_contacts: None,
        dependants: None,
        qualifications: None,
    };
    let today = today(tx).await?;
    if data
        .birth_date
        .is_some_and(|date| date.civil_date().as_naive() >= today)
    {
        check.fail("birth_date", "IN_FUTURE");
    }
    let mut problems = match check.finish() {
        Ok(()) => Vec::new(),
        Err(error) => error.details,
    };
    // The address: the home module's rules (the e-mail is checked above).
    if data.national_address.is_some() || data.home_country_address.is_some() {
        let home_input = EmployeeHomeInput {
            personal_email: None,
            national_address: data.national_address.clone(),
            home_country_address: data.home_country_address.clone(),
        };
        match home::validate(&home_input) {
            Ok(home) => {
                clean.national_address = home.national_address;
                clean.home_country_address = home.home_country_address;
            }
            Err(error) => problems.extend(refusals(error)?),
        }
    }
    if let Some(contacts) = &data.emergency_contacts {
        if contacts.len() > MAX_EMERGENCY_CONTACTS {
            problems.push(field_error("emergency_contacts", "TOO_MANY"));
        } else {
            let mut checked = Vec::with_capacity(contacts.len());
            for (index, contact) in contacts.iter().enumerate() {
                match emergency::validate(contact) {
                    Ok(contact) => checked.push(contact),
                    Err(error) => problems.extend(indexed("emergency_contacts", index, error)?),
                }
            }
            clean.emergency_contacts = Some(checked);
        }
    }
    if let Some(people) = &data.dependants {
        if people.len() > MAX_DEPENDANTS {
            problems.push(field_error("dependants", "TOO_MANY"));
        } else {
            let mut checked = Vec::with_capacity(people.len());
            for (index, person) in people.iter().enumerate() {
                match dependants::validate(tx, person).await {
                    Ok(person) => checked.push(person),
                    Err(error) => problems.extend(indexed("dependants", index, error)?),
                }
            }
            clean.dependants = Some(checked);
        }
    }
    if let Some(items) = &data.qualifications {
        if items.len() > MAX_QUALIFICATIONS {
            problems.push(field_error("qualifications", "TOO_MANY"));
        } else {
            let mut checked = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                match qualifications::validate(tx, item).await {
                    Ok(item) => checked.push(item),
                    Err(error) => problems.extend(indexed("qualifications", index, error)?),
                }
            }
            clean.qualifications = Some(checked);
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    Ok(clean)
}

/// The codes of `required` that hold no value in `data`.
pub(crate) fn missing(data: &PrehireData, required: &[String]) -> Result<Vec<String>, AppError> {
    let filled = filled_codes(data)?;
    Ok(required
        .iter()
        .filter(|code| !filled.contains(*code))
        .cloned()
        .collect())
}

fn filled(value: &Option<String>) -> Option<String> {
    value.clone().filter(|text| !text.trim().is_empty())
}

/// The field errors of a refused validation; another error stays one.
fn refusals(error: AppError) -> Result<Vec<FieldError>, AppError> {
    if error.code == kernel::ErrorCode::ValidationFailed {
        Ok(error.details)
    } else {
        Err(error)
    }
}

fn indexed(list: &str, index: usize, error: AppError) -> Result<Vec<FieldError>, AppError> {
    Ok(refusals(error)?
        .into_iter()
        .map(|problem| FieldError {
            field: format!("{list}[{index}].{}", problem.field),
            code: problem.code,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prehire::form::CATALOGUE;

    #[test]
    fn every_catalogue_code_is_a_field_of_the_data_and_back() {
        let full = PrehireData {
            first_name_ar: Some("x".into()),
            second_name_ar: Some("x".into()),
            third_name_ar: Some("x".into()),
            family_name_ar: Some("x".into()),
            first_name_en: Some("x".into()),
            second_name_en: Some("x".into()),
            third_name_en: Some("x".into()),
            family_name_en: Some("x".into()),
            nationality: Some("SAU".into()),
            gender: Some(Gender::Female),
            birth_date: Some(RecordedDate::gregorian(
                kernel::CivilDate::from_ymd(1995, 1, 1).unwrap(),
            )),
            national_id: Some("1000000001".into()),
            iqama_number: Some("2000000001".into()),
            passport_number: Some("A1234567".into()),
            mobile: Some("0500000000".into()),
            personal_email: Some("x@example.test".into()),
            national_address: Some(NationalAddress {
                city: Some("Riyadh".into()),
                ..NationalAddress::default()
            }),
            home_country_address: Some(HomeCountryAddress {
                country: "EGY".into(),
                city: None,
                address: "x".into(),
            }),
            iban: Some("SA0380000000608010167519".into()),
            emergency_contacts: Some(vec![EmergencyContactInput {
                name: "x".into(),
                relationship: emergency::EmergencyRelationship::Sibling,
                phone: "0500000001".into(),
                second_phone: None,
                call_order: 1,
            }]),
            dependants: Some(vec![DependantInput {
                name: "x".into(),
                relationship: dependants::DependantRelationship::Son,
                identity_number: None,
                birth_date: None,
                purposes: vec![dependants::DependantPurpose::MedicalInsurance],
            }]),
            qualifications: Some(vec![QualificationInput {
                level: qualifications::QualificationLevel::Bachelor,
                subject: "x".into(),
                institution: None,
                country: None,
                obtained_on: None,
                expires_on: None,
            }]),
        };
        let filled = filled_codes(&full).unwrap();
        let catalogue: BTreeSet<String> = CATALOGUE
            .iter()
            .map(|(code, _)| (*code).to_owned())
            .collect();
        assert_eq!(filled, catalogue);
        assert!(filled_codes(&PrehireData::default()).unwrap().is_empty());
    }

    #[test]
    fn empty_texts_and_lists_are_missing() {
        let data = PrehireData {
            first_name_ar: Some("  ".into()),
            family_name_ar: Some("موظف".into()),
            emergency_contacts: Some(vec![]),
            ..PrehireData::default()
        };
        let required = vec![
            "first_name_ar".to_owned(),
            "family_name_ar".to_owned(),
            "emergency_contacts".to_owned(),
        ];
        assert_eq!(
            missing(&data, &required).unwrap(),
            ["first_name_ar", "emergency_contacts"]
        );
    }

    #[test]
    fn an_overlay_takes_exactly_the_named_fields() {
        let his = PrehireData {
            iban: Some("SA0380000000608010167519".into()),
            mobile: Some("0500000000".into()),
            ..PrehireData::default()
        };
        let hr = PrehireData {
            mobile: Some("0500000009".into()),
            ..PrehireData::default()
        };
        let merged = overlay(&his, &hr, &["mobile", "first_name_ar"]).unwrap();
        assert_eq!(merged.mobile.as_deref(), Some("0500000009"));
        assert_eq!(merged.iban, his.iban);
        assert_eq!(merged.first_name_ar, None);
        let kept = only(&his, &["iban"]).unwrap();
        assert_eq!(kept.iban, his.iban);
        assert_eq!(kept.mobile, None);
    }

    #[test]
    fn the_audit_names_changed_codes_only() {
        let before = PrehireData::default();
        let after = PrehireData {
            iban: Some("SA0380000000608010167519".into()),
            ..PrehireData::default()
        };
        let changed = changed_codes(&before, &after).unwrap();
        assert_eq!(changed.into_iter().collect::<Vec<_>>(), ["iban"]);
    }
}
