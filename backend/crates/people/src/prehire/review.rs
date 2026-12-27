//! HR's side of a sent file (T-0264 S2). Needs `people.employee.write` over the whole company, like
//! drafts; only a SUBMITTED space is reviewed.
//!
//! - **Per section** ([`decide`]): HR accepts it as sent, or with its own values of that section
//!   (checked like his), or takes the acceptance back. HR's values are sealed in their own column
//!   and never shown to the new hire ([`super::own`] reads only his submission).
//! - **Send back** ([`send_back`]): the whole file goes back to him with a reason; the space is
//!   OPEN again, HR's review is dropped, he sees the reason, changes and sends again.
//! - **Publish** ([`publish`]): in ONE transaction the draft is finished with the accepted values
//!   (the fields a draft holds go into it and pass the checks of finishing a draft), the other
//!   accepted values are written to the new employee through the people write paths (home data,
//!   emergency contacts, dependants, qualifications; each audited by its module), the files of the
//!   accepted papers move to his file (files module), and HR decides whether the person's sign-in
//!   becomes the employee's (s720-5). A section that was not accepted is not written. One audit
//!   event names the space, the sections written and left out, the field codes and the file count.
//! - The audit keeps sections and field codes, never a value and never HR's reason.

use std::collections::BTreeSet;

use audit::RequestMeta;
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::data::{self, MAX_BYTES, PrehireData};
use super::form::section_of;
use super::papers::{self, EMPLOYEE_HIRE_PAPER, PREHIRE_PAPER};
use super::{
    PrehireSection, PrehireSpace, PrehireStatus, RETURN_NOTE, REVIEW, SECTION_REVIEW, SUBMISSION,
    SUBMISSION_PUBLISH, SUBMISSION_RETURN, SpaceRow, link_sign_in, live_of_draft, mark_hired,
    present, record, row_of,
};
use crate::common::{conflict, field_error, write_failed};
use crate::dependants;
use crate::drafts::{self, EmployeeDraftData};
use crate::emergency;
use crate::employees::Employee;
use crate::home::{self, EmployeeHomeInput};
use crate::payroll_details::{mask, unmask};
use crate::personal;
use crate::qualifications;
use crate::{Ctx, EMPLOYEE_WRITE, PERSONAL_READ, PERSONAL_WRITE};

/// HR's reason when it sends a file back, at most this many characters.
pub const MAX_REASON_CHARS: usize = 1000;

/// The fields of his form that belong to the private part of an employee file (`people.personal.*`,
/// like home data, emergency contacts and dependants): reading them in a review needs
/// `people.personal.read` and is audited; HR's own values of them need `people.personal.write`.
const PERSONAL_CODES: [&str; 5] = [
    "personal_email",
    "national_address",
    "home_country_address",
    "emergency_contacts",
    "dependants",
];

/// The fields a draft holds: publishing writes them into the draft before it is finished.
const DRAFT_CODES: [&str; 16] = [
    "first_name_ar",
    "second_name_ar",
    "third_name_ar",
    "family_name_ar",
    "first_name_en",
    "second_name_en",
    "third_name_en",
    "family_name_en",
    "nationality",
    "gender",
    "birth_date",
    "national_id",
    "iqama_number",
    "passport_number",
    "mobile",
    "iban",
];

/// One section as HR reviews it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehireSectionReview {
    pub section: PrehireSection,
    /// Publishing writes this section.
    pub accepted: bool,
    /// HR replaced his values of this section with its own.
    pub edited: bool,
    /// The codes whose value HR changed (in `reviewed`, against `submitted`).
    pub changed_fields: Vec<String>,
}

/// A sent file with HR's review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehireReview {
    pub space: PrehireSpace,
    /// The draft's version: send it with `publish`.
    pub draft_version: i32,
    /// What he sent.
    pub submitted: PrehireData,
    /// What publishing writes for an accepted section: his values with HR's edits.
    pub reviewed: PrehireData,
    /// The draft's current values of the same fields (only the fields a draft holds), to show
    /// beside his.
    pub draft: PrehireData,
    /// Every section asked, in form order.
    pub sections: Vec<PrehireSectionReview>,
}

/// HR's decision on one section.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehireSectionInput {
    /// `space.version` as read; 409 `version` CHANGED when it moved meanwhile.
    pub version: i32,
    /// Publishing writes this section.
    pub accepted: bool,
    /// HR's values of this section's fields (every field of the section is replaced; only the
    /// fields of the section on his form); null = his values as sent. Not for PAPERS.
    pub data: Option<PrehireData>,
}

/// Send the whole file back to the new hire.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehireReturnInput {
    /// `space.version` as read.
    pub version: i32,
    /// What he should change: 1–1000 characters; he reads it as written.
    pub reason: String,
}

/// What happens to the sign-in the person used for his space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrehireSignIn {
    /// It becomes the new employee's user (no role until somebody gives him one).
    Link,
    /// Its access ends; the employee gets a user later, by an ordinary invitation.
    Drop,
}

impl PrehireSignIn {
    const fn name(self) -> &'static str {
        match self {
            PrehireSignIn::Link => "LINK",
            PrehireSignIn::Drop => "DROP",
        }
    }
}

/// Publish the reviewed file and finish the draft.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehirePublishInput {
    /// `space.version` as read.
    pub version: i32,
    /// `draft_version` as read; 409 `version` DRAFT_CHANGED when somebody saved the draft meanwhile.
    pub draft_version: i32,
    /// HR has checked the address that accepted the invitation (the space's invitation) and
    /// decides about that sign-in.
    pub sign_in: PrehireSignIn,
}

/// Needs `people.employee.write`, and `people.personal.read` when his form has a private field
/// (personal e-mail, addresses, emergency contacts, dependants; 403 otherwise). The draft's sent
/// file with HR's review. 404 without a live space; 409 `space` NOT_SUBMITTED while the person has
/// not sent it. Opening private fields is audited (`people.personal.view` on the space, field codes
/// only).
pub async fn get(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
) -> Result<PrehireReview, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    crate::drafts::ensure_live(&mut tx, draft_id).await?;
    let row = sent(&mut tx, draft_id, None).await?;
    let private = open_private(&mut tx, ctx, &row).await?;
    let review = view(&mut tx, ctx, draft_id, &row).await?;
    record_view(&mut tx, ctx, meta, &row, &private).await?;
    tx.commit().await?;
    Ok(review)
}

/// Needs `people.employee.write`, `people.personal.read` like [`get`], and `people.personal.write`
/// for HR's own values of a private field. Accepts a section (as sent, or with HR's values of it) or takes
/// the acceptance back. 400 `section` NOT_ASKED, `data` NOT_EDITABLE (PAPERS), the field errors of
/// his own checks (`<code>` NOT_ON_FORM for a field outside the section or his form). Audited
/// (section, accepted, changed field codes).
pub async fn decide(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
    section: PrehireSection,
    input: &PrehireSectionInput,
) -> Result<PrehireReview, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    crate::drafts::lock_live(&mut tx, draft_id).await?;
    let row = sent(&mut tx, draft_id, Some(input.version)).await?;
    if !row.sections.contains(&section) {
        return Err(AppError::validation(vec![field_error(
            "section",
            "NOT_ASKED",
        )]));
    }
    let private = open_private(&mut tx, ctx, &row).await?;
    let codes = codes_of(&row, section);
    if input.data.is_some() && codes.iter().any(|code| is_private(code)) {
        ctx.caller.require(&mut tx, PERSONAL_WRITE).await?;
    }
    let code_refs: Vec<&str> = codes.iter().map(String::as_str).collect();
    let submitted = submitted(&mut tx, ctx, &row).await?;
    let mut edits = edits(&mut tx, ctx, &row).await?;
    let mut edited: BTreeSet<PrehireSection> = row.edited_sections.iter().copied().collect();
    match &input.data {
        Some(_) if section == PrehireSection::Papers => {
            return Err(AppError::validation(vec![field_error(
                "data",
                "NOT_EDITABLE",
            )]));
        }
        Some(values) => {
            // The review shows the identity numbers and the IBAN masked (s818-1, q818-1): a mask sent back
            // unchanged keeps the current value.
            let current = reviewed_of(&submitted, &edits, &row, &edited)?;
            let values = PrehireData {
                national_id: unmask(&values.national_id, current.national_id.as_deref()),
                iqama_number: unmask(&values.iqama_number, current.iqama_number.as_deref()),
                passport_number: unmask(
                    &values.passport_number,
                    current.passport_number.as_deref(),
                ),
                iban: unmask(&values.iban, current.iban.as_deref()),
                ..values.clone()
            };
            let clean = data::validate(&mut tx, &values, &codes).await?;
            edits = data::overlay(&edits, &clean, &code_refs)?;
            edited.insert(section);
        }
        None => {
            edits = data::overlay(&edits, &PrehireData::default(), &code_refs)?;
            edited.remove(&section);
        }
    }
    let mut accepted: BTreeSet<PrehireSection> = row.accepted_sections.iter().copied().collect();
    if input.accepted {
        accepted.insert(section);
    } else {
        accepted.remove(&section);
    }
    let sealed = if edited.is_empty() {
        None
    } else {
        let payload = serde_json::to_string(&edits).map_err(|_| AppError::internal())?;
        if payload.len() > MAX_BYTES {
            return Err(AppError::validation(vec![field_error("data", "TOO_LONG")]));
        }
        REVIEW
            .seal_opt(ctx.keyring, &mut tx, row.id, Some(&payload))
            .await?
    };
    sqlx::query(
        "UPDATE prehire_spaces SET accepted_sections = $3, edited_sections = $4, review_enc = $5, \
         version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(row.id)
    .bind(texts(&accepted))
    .bind(texts(&edited))
    .bind(sealed)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("review pre-hire section", &[]))?;
    let reviewed = reviewed_of(&submitted, &edits, &row, &edited)?;
    let changed = changed_in(&submitted, &reviewed, &code_refs)?;
    let after = json!({
        "section": section.db_value(),
        "accepted": input.accepted,
        "edited": edited.contains(&section),
        "changed_fields": changed,
    });
    record(&mut tx, ctx, meta, SECTION_REVIEW, row.id, after).await?;
    let row = row_of(&mut tx, row.id).await?;
    let review = view(&mut tx, ctx, draft_id, &row).await?;
    record_view(&mut tx, ctx, meta, &row, &private).await?;
    tx.commit().await?;
    Ok(review)
}

/// Needs `people.employee.write`. Sends the whole file back with HR's reason: OPEN again, HR's
/// review dropped; the person sees the reason, changes and sends again. 400 `reason` REQUIRED /
/// TOO_LONG. Audited (never the reason).
pub async fn send_back(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
    input: &PrehireReturnInput,
) -> Result<PrehireSpace, AppError> {
    let reason = input.reason.trim();
    if reason.is_empty() {
        return Err(AppError::validation(vec![field_error(
            "reason", "REQUIRED",
        )]));
    }
    if reason.chars().count() > MAX_REASON_CHARS {
        return Err(AppError::validation(vec![field_error(
            "reason", "TOO_LONG",
        )]));
    }
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    crate::drafts::lock_live(&mut tx, draft_id).await?;
    let row = sent(&mut tx, draft_id, Some(input.version)).await?;
    let note = RETURN_NOTE
        .seal_opt(ctx.keyring, &mut tx, row.id, Some(reason))
        .await?;
    sqlx::query(
        "UPDATE prehire_spaces SET status = 'OPEN', accepted_sections = '{}', edited_sections = '{}', \
         review_enc = NULL, return_note_enc = $3, returned_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(row.id)
    .bind(note)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("send pre-hire file back", &[]))?;
    record(&mut tx, ctx, meta, SUBMISSION_RETURN, row.id, json!({})).await?;
    let space = present(&mut tx, row.id).await?;
    tx.commit().await?;
    Ok(space)
}

/// Needs `people.employee.write`, and `people.personal.write` when an accepted section is home
/// data, emergency contacts or dependants (403 otherwise). Finishes the draft with the accepted
/// values and writes the rest of them to the new employee, all or nothing (the refusals of
/// finishing a draft: 400 names every missing or wrong field). Returns the new employee. Audited.
pub async fn publish(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
    input: &PrehirePublishInput,
) -> Result<Employee, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let draft = drafts::lock_data(&mut tx, ctx.keyring, draft_id, input.draft_version).await?;
    let row = sent(&mut tx, draft_id, Some(input.version)).await?;
    let membership = row.membership_id.ok_or_else(AppError::internal)?;
    let accepted: BTreeSet<PrehireSection> = row.accepted_sections.iter().copied().collect();
    let personal = accepted.iter().any(|section| {
        matches!(
            section,
            PrehireSection::Address
                | PrehireSection::EmergencyContacts
                | PrehireSection::Dependants
        )
    }) || (accepted.contains(&PrehireSection::Personal)
        && row.field_codes.iter().any(|code| code == "personal_email"));
    if personal {
        ctx.caller.require(&mut tx, PERSONAL_WRITE).await?;
    }
    let submitted = submitted(&mut tx, ctx, &row).await?;
    let edits = edits(&mut tx, ctx, &row).await?;
    let edited: BTreeSet<PrehireSection> = row.edited_sections.iter().copied().collect();
    let reviewed = reviewed_of(&submitted, &edits, &row, &edited)?;
    // Only the accepted sections, and of them only the fields of his form.
    let written: Vec<String> = row
        .field_codes
        .iter()
        .filter(|code| section_of(code).is_some_and(|section| accepted.contains(&section)))
        .cloned()
        .collect();
    let written_refs: Vec<&str> = written.iter().map(String::as_str).collect();
    let reviewed = data::only(&reviewed, &written_refs)?;

    let merged = into_draft(&draft, &reviewed)?;
    let employee = drafts::employee_from(&mut tx, ctx, meta, &merged).await?;
    write_rest(&mut tx, ctx, meta, employee.id, &reviewed).await?;
    let mut files_moved = 0;
    if accepted.contains(&PrehireSection::Papers) {
        let actor = audit::Actor::from_principal(&ctx.caller.principal);
        for paper in papers::of_space(&mut tx, row.id).await? {
            files_moved += files::lifecycle::move_of_record(
                &mut tx,
                &actor,
                meta,
                (PREHIRE_PAPER, paper.id),
                (EMPLOYEE_HIRE_PAPER, paper.id),
            )
            .await?;
        }
    }
    mark_hired(&mut tx, row.id, employee.id, true).await?;
    match input.sign_in {
        PrehireSignIn::Link => link_sign_in(&mut tx, membership, employee.id).await?,
        PrehireSignIn::Drop => super::end_access(&mut tx, membership).await?,
    }
    drafts::end_finished(&mut tx, ctx, meta, draft_id, employee.id).await?;
    let left_out: Vec<&str> = row
        .sections
        .iter()
        .filter(|section| !accepted.contains(section))
        .map(|section| section.db_value())
        .collect();
    let filled = data::filled_codes(&reviewed)?;
    let after = json!({
        "employee_id": employee.id,
        "draft_id": draft_id,
        "published": texts(&accepted),
        "left_out": left_out,
        "fields": filled,
        "files": files_moved,
        "sign_in": input.sign_in.name(),
    });
    record(&mut tx, ctx, meta, SUBMISSION_PUBLISH, row.id, after).await?;
    tx.commit().await?;
    Ok(employee)
}

// --- rows and values ------------------------------------------------------------------------------------

/// The draft's live space (locked) while it is SUBMITTED, at `version` when given. 404 without a
/// live space; 409 `space` NOT_SUBMITTED; 409 `version` CHANGED.
async fn sent(
    tx: &mut TenantTx,
    draft_id: Uuid,
    version: Option<i32>,
) -> Result<SpaceRow, AppError> {
    let (id, _) = live_of_draft(tx, draft_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let row = row_of(tx, id).await?;
    if row.status != PrehireStatus::Submitted {
        return Err(conflict(
            "space",
            "NOT_SUBMITTED",
            "The new hire has not sent his file yet.",
        ));
    }
    if version.is_some_and(|version| version != row.version) {
        return Err(conflict(
            "version",
            "CHANGED",
            "Somebody changed this review meanwhile; load it again.",
        ));
    }
    Ok(row)
}

async fn view(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    draft_id: Uuid,
    row: &SpaceRow,
) -> Result<PrehireReview, AppError> {
    let (draft_version, draft) = drafts::data_of(tx, ctx.keyring, draft_id).await?;
    let submitted = submitted(tx, ctx, row).await?;
    let edits = edits(tx, ctx, row).await?;
    let edited: BTreeSet<PrehireSection> = row.edited_sections.iter().copied().collect();
    let reviewed = reviewed_of(&submitted, &edits, row, &edited)?;
    let form: Vec<&str> = row.field_codes.iter().map(String::as_str).collect();
    let draft = data::only(&of_draft(&draft), &form)?;
    let mut sections = Vec::with_capacity(row.sections.len());
    for section in &row.sections {
        let codes = codes_of(row, *section);
        let code_refs: Vec<&str> = codes.iter().map(String::as_str).collect();
        sections.push(PrehireSectionReview {
            section: *section,
            accepted: row.accepted_sections.contains(section),
            edited: edited.contains(section),
            changed_fields: changed_in(&submitted, &reviewed, &code_refs)?,
        });
    }
    let space = present(tx, row.id).await?;
    // HR sees the identity numbers and the IBAN masked to their last 4 (T-0116 s818-1, q818-1); publishing writes
    // the whole ones. The new hire's own form shows him his own numbers whole (orch decision #818-3).
    let masked = |data: PrehireData| PrehireData {
        national_id: data.national_id.as_deref().map(mask),
        iqama_number: data.iqama_number.as_deref().map(mask),
        passport_number: data.passport_number.as_deref().map(mask),
        iban: data.iban.as_deref().map(mask),
        ..data
    };
    Ok(PrehireReview {
        space,
        draft_version,
        submitted: masked(submitted),
        reviewed: masked(reviewed),
        draft: masked(draft),
        sections,
    })
}

fn is_private(code: &str) -> bool {
    PERSONAL_CODES.contains(&code)
}

/// The private codes on his form; when there are any, the caller must hold `people.personal.read`.
async fn open_private(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    row: &SpaceRow,
) -> Result<Vec<String>, AppError> {
    let private: Vec<String> = row
        .field_codes
        .iter()
        .filter(|code| is_private(code))
        .cloned()
        .collect();
    if !private.is_empty() {
        ctx.caller.require(tx, PERSONAL_READ).await?;
    }
    Ok(private)
}

/// `people.personal.view` on the space for an opening that showed private fields: codes only.
async fn record_view(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    row: &SpaceRow,
    private: &[String],
) -> Result<(), AppError> {
    if private.is_empty() {
        return Ok(());
    }
    let after = json!({ "section": "PREHIRE_REVIEW", "fields": private });
    record(tx, ctx, meta, personal::VIEW, row.id, after).await
}

/// The codes of `section` on his form.
fn codes_of(row: &SpaceRow, section: PrehireSection) -> Vec<String> {
    row.field_codes
        .iter()
        .filter(|code| section_of(code) == Some(section))
        .cloned()
        .collect()
}

/// His values with HR's values of the edited sections.
fn reviewed_of(
    submitted: &PrehireData,
    edits: &PrehireData,
    row: &SpaceRow,
    edited: &BTreeSet<PrehireSection>,
) -> Result<PrehireData, AppError> {
    let codes: Vec<String> = edited
        .iter()
        .flat_map(|section| codes_of(row, *section))
        .collect();
    let code_refs: Vec<&str> = codes.iter().map(String::as_str).collect();
    data::overlay(submitted, edits, &code_refs)
}

/// The codes among `codes` whose value differs between the two.
fn changed_in(
    before: &PrehireData,
    after: &PrehireData,
    codes: &[&str],
) -> Result<Vec<String>, AppError> {
    Ok(data::changed_codes(before, after)?
        .into_iter()
        .filter(|code| codes.contains(&code.as_str()))
        .collect())
}

async fn submitted(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    row: &SpaceRow,
) -> Result<PrehireData, AppError> {
    let payload = SUBMISSION
        .open_opt(ctx.keyring, tx, row.id, row.submission_enc.as_deref())
        .await?;
    parse(payload)
}

/// HR's values (empty before its first edit).
async fn edits(tx: &mut TenantTx, ctx: &Ctx<'_>, row: &SpaceRow) -> Result<PrehireData, AppError> {
    let payload = REVIEW
        .open_opt(ctx.keyring, tx, row.id, row.review_enc.as_deref())
        .await?;
    parse(payload)
}

fn parse(payload: Option<String>) -> Result<PrehireData, AppError> {
    let Some(payload) = payload else {
        return Ok(PrehireData::default());
    };
    serde_json::from_str(&payload).map_err(|_| {
        // The parser's message may quote the content.
        tracing::error!("a stored pre-hire submission or review does not parse");
        AppError::internal()
    })
}

fn texts(sections: &BTreeSet<PrehireSection>) -> Vec<&'static str> {
    sections.iter().map(|section| section.db_value()).collect()
}

/// The draft's values of the fields a draft holds.
fn of_draft(draft: &EmployeeDraftData) -> PrehireData {
    PrehireData {
        first_name_ar: draft.first_name_ar.clone(),
        second_name_ar: draft.second_name_ar.clone(),
        third_name_ar: draft.third_name_ar.clone(),
        family_name_ar: draft.family_name_ar.clone(),
        first_name_en: draft.first_name_en.clone(),
        second_name_en: draft.second_name_en.clone(),
        third_name_en: draft.third_name_en.clone(),
        family_name_en: draft.family_name_en.clone(),
        nationality: draft.nationality.clone(),
        gender: draft.gender,
        birth_date: draft.birth_date,
        national_id: draft.national_id.clone(),
        iqama_number: draft.iqama_number.clone(),
        passport_number: draft.passport_number.clone(),
        mobile: draft.mobile.clone(),
        iban: draft.iban.clone(),
        ..PrehireData::default()
    }
}

/// The draft with the published values of the fields a draft holds; an empty value keeps the
/// draft's.
fn into_draft(
    draft: &EmployeeDraftData,
    published: &PrehireData,
) -> Result<EmployeeDraftData, AppError> {
    let (Ok(Value::Object(mut merged)), Ok(Value::Object(values))) =
        (serde_json::to_value(draft), serde_json::to_value(published))
    else {
        return Err(AppError::internal());
    };
    for code in DRAFT_CODES {
        match values.get(code) {
            None | Some(Value::Null) => {}
            Some(Value::String(text)) if text.trim().is_empty() => {}
            Some(value) => {
                merged.insert(code.to_owned(), value.clone());
            }
        }
    }
    serde_json::from_value(Value::Object(merged)).map_err(|_| AppError::internal())
}

/// The published values that live outside the draft, through the people write paths.
async fn write_rest(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    published: &PrehireData,
) -> Result<(), AppError> {
    if published.personal_email.is_some()
        || published.national_address.is_some()
        || published.home_country_address.is_some()
    {
        let input = EmployeeHomeInput {
            personal_email: published.personal_email.clone(),
            national_address: published.national_address.clone(),
            home_country_address: published.home_country_address.clone(),
        };
        home::update_in(tx, ctx, meta, employee_id, &input).await?;
    }
    for contact in published.emergency_contacts.iter().flatten() {
        emergency::create_in(tx, ctx, meta, employee_id, contact).await?;
    }
    for person in published.dependants.iter().flatten() {
        dependants::create_in(tx, ctx, meta, employee_id, person).await?;
    }
    for item in published.qualifications.iter().flatten() {
        qualifications::create_in(tx, ctx, meta, employee_id, item).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::employees::Gender;

    #[test]
    fn every_private_code_is_a_catalogue_code_outside_the_draft() {
        for code in PERSONAL_CODES {
            assert!(section_of(code).is_some(), "{code}");
            assert!(!DRAFT_CODES.contains(&code), "{code}");
        }
    }

    #[test]
    fn every_draft_code_is_a_catalogue_code_and_a_draft_field() {
        let draft = serde_json::to_value(EmployeeDraftData::default()).unwrap();
        for code in DRAFT_CODES {
            assert!(section_of(code).is_some(), "{code}");
            assert!(draft.get(code).is_some(), "{code}");
        }
    }

    #[test]
    fn publishing_into_the_draft_keeps_its_values_where_nothing_was_sent() {
        let draft = EmployeeDraftData {
            employee_code: Some("E-1".into()),
            first_name_ar: Some("قديم".into()),
            mobile: Some("0500000001".into()),
            ..EmployeeDraftData::default()
        };
        let published = PrehireData {
            first_name_ar: Some("جديد".into()),
            mobile: Some("  ".into()),
            gender: Some(Gender::Male),
            personal_email: Some("x@example.test".into()),
            ..PrehireData::default()
        };
        let merged = into_draft(&draft, &published).unwrap();
        assert_eq!(merged.first_name_ar.as_deref(), Some("جديد"));
        assert_eq!(merged.mobile.as_deref(), Some("0500000001"));
        assert_eq!(merged.gender, Some(Gender::Male));
        assert_eq!(merged.employee_code.as_deref(), Some("E-1"));
        assert_eq!(of_draft(&merged).first_name_ar.as_deref(), Some("جديد"));
    }
}
