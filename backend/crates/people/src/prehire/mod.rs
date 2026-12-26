//! The new hire fills his own file (card T-0264 S1, migration 0090).
//!
//! HR starts an employee draft ([`crate::drafts`]), picks the sections the person fills and invites
//! him by e-mail. The invitation itself is the identity module's (kind `PREHIRE`): the api opens
//! the transaction here ([`invite`], [`resend`], [`cancel`]), lets identity write and send the
//! invitation in it, and commits. Accepting makes a pre-hire membership linked to the space; its
//! sessions reach only the pre-hire routes (api session layer) and hold no role.
//!
//! - **The space** (`prehire_spaces`): the chosen sections, a copy of the company's form
//!   ([`form`]) and paper list at the time of the invitation, the person's membership, the privacy
//!   notice he accepted (version + time) and his submission: ONE ciphertext bound to the row
//!   (ADR-0013). Statuses: OPEN (he fills) → SUBMITTED (he sent it; HR reviews in S2) → HIRED (the
//!   draft was finished), or CLOSED (cancelled, or the draft discarded). One live space per draft.
//! - **Rights**: HR = `people.employee.write` over the whole company, like drafts. The person = the
//!   membership linked to the space, nothing else ([`own`]); another person's space, an employee or
//!   any HR route is out of his reach.
//! - **Nothing reaches the file** from here: the submission stays beside the draft until HR
//!   reviews it ([`review`], S2): per section HR accepts it as sent or with its own values (which
//!   the new hire never sees), sends the whole file back with a reason (OPEN again), or publishes
//!   it: the accepted values go into the draft and, through the people write paths, into the new
//!   employee's file, the papers to his file (files module), all in the draft's finish. HR decides
//!   there whether the person's sign-in becomes the employee's (s720-5). A draft whose person has
//!   joined is finished only by publishing (or after cancelling); cancelling ends his access at once.
//! - The database keeps the statuses forward-only and final rows frozen (migration 0097).
//! - The audit keeps sections, field codes and counts, never a value.

pub mod data;
pub mod form;
pub mod own;
pub mod papers;
pub mod review;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

pub use data::PrehireData;
pub use form::{PrehireFormField, PrehireSection};

use crate::common::{conflict, field_error, query_failed, write_failed};
use crate::crypto::SealedText;
use crate::{Ctx, EMPLOYEE_WRITE};

pub const SPACE_INVITE: Action = Action::new("people.prehire.invite");
pub const SPACE_RESEND: Action = Action::new("people.prehire.resend");
pub const SPACE_CANCEL: Action = Action::new("people.prehire.cancel");
pub const SPACE_HIRE: Action = Action::new("people.prehire.hire");
pub const PRIVACY_ACCEPT: Action = Action::new("people.prehire.privacy_accept");
pub const SUBMISSION_SAVE: Action = Action::new("people.prehire.save");
pub const SUBMISSION_SEND: Action = Action::new("people.prehire.submit");
pub const SECTION_REVIEW: Action = Action::new("people.prehire.review");
pub const SUBMISSION_RETURN: Action = Action::new("people.prehire.return");
pub const SUBMISSION_PUBLISH: Action = Action::new("people.prehire.publish");
const ENTITY_TYPE: &str = "prehire_space";

/// The version of the privacy notice shown before the new hire enters anything (its texts are the
/// web's, key `prehire.notice.*`). A new text gets a new version, and an acceptance of an older one
/// no longer counts.
pub const PRIVACY_NOTICE_VERSION: &str = "prehire-2026-12-26";

pub(crate) const SUBMISSION: SealedText = SealedText {
    table: "prehire_spaces",
    column: "submission_enc",
};
/// HR's values of the sections it edited (never shown to the new hire).
pub(crate) const REVIEW: SealedText = SealedText {
    table: "prehire_spaces",
    column: "review_enc",
};
/// HR's reason for sending the file back.
pub(crate) const RETURN_NOTE: SealedText = SealedText {
    table: "prehire_spaces",
    column: "return_note_enc",
};

/// Where a space stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrehireStatus {
    /// Invited; he fills (or has not opened it yet: see `joined`).
    Open,
    /// He sent his file; HR reviews it.
    Submitted,
    /// The draft was finished: he is an employee.
    Hired,
    /// Cancelled, or the draft discarded: his access has ended.
    Closed,
}

impl PrehireStatus {
    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "OPEN" => Ok(PrehireStatus::Open),
            "SUBMITTED" => Ok(PrehireStatus::Submitted),
            "HIRED" => Ok(PrehireStatus::Hired),
            "CLOSED" => Ok(PrehireStatus::Closed),
            _ => Err(sqlx::Error::Decode("unknown pre-hire status".into())),
        }
    }

    const fn is_live(self) -> bool {
        matches!(self, PrehireStatus::Open | PrehireStatus::Submitted)
    }
}

/// How many files a paper holds (the files module's check).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehirePaperFiles {
    /// Passed the check, or still being checked.
    pub usable: i64,
    /// Of the usable ones: still being checked.
    pub being_checked: i64,
    /// Refused by the check (harmful, or the check failed).
    pub refused: i64,
}

/// One paper of a space. Its files: `/v1/files` with `owner_type` `prehire_paper` and `owner_id`
/// this id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehirePaper {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    pub required: bool,
    pub files: PrehirePaperFiles,
}

/// A pre-hire space, as HR and its person see it (never the values: see [`own::PrehireOwn`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehireSpace {
    pub id: Uuid,
    /// Null once the draft is finished or deleted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub draft_id: Option<Uuid>,
    /// The employee the draft became (status HIRED).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_id: Option<Uuid>,
    pub status: PrehireStatus,
    /// The parts HR asked for, in form order.
    pub sections: Vec<PrehireSection>,
    /// The fields of those parts, from the company's form at the time of the invitation.
    pub fields: Vec<PrehireFormField>,
    /// The papers to upload; empty unless PAPERS is asked.
    pub papers: Vec<PrehirePaper>,
    /// True once the person accepted the invitation (he has a sign-in for this space).
    pub joined: bool,
    /// The notice version he must accept before he enters anything.
    pub privacy_notice_version: String,
    /// The version he accepted, and when; null = not accepted yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub privacy_accepted_version: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub privacy_accepted_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub submitted_at: Option<Timestamp>,
    /// When HR last sent the file back (T-0264 S2); null = never.
    pub returned_at: Option<Timestamp>,
    /// When HR published the file into the employee file (status HIRED); null otherwise.
    pub published_at: Option<Timestamp>,
    /// +1 on every save of his submission and every step of HR's review; send it back with the
    /// next change.
    pub version: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Invite (or invite again with other sections, while nobody has joined).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehireInviteInput {
    /// Where the invitation goes (ASCII; compared in lower case). Not stored on the draft.
    pub email: String,
    /// At least one; duplicates are ignored.
    pub sections: Vec<PrehireSection>,
}

// --- HR -----------------------------------------------------------------------------------------------

/// Needs `people.employee.write`. The draft's live space, or else its newest one, or none; the
/// caller adds the invitation (identity) and commits. 404 for an unknown or ended draft.
pub async fn status(
    ctx: &Ctx<'_>,
    draft_id: Uuid,
) -> Result<(TenantTx, Option<PrehireSpace>), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    crate::drafts::ensure_live(&mut tx, draft_id).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM prehire_spaces WHERE tenant_id = $1 AND draft_id = $2 \
         ORDER BY (status IN ('OPEN', 'SUBMITTED')) DESC, created_at DESC, id DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(draft_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find pre-hire space"))?;
    let space = match id {
        Some(id) => Some(present(&mut tx, id).await?),
        None => None,
    };
    Ok((tx, space))
}

/// Needs `people.employee.write`. Opens the draft's space (a copy of the company's form for the
/// chosen sections) or, while nobody has joined it, changes its sections; the caller sends the
/// invitation (identity) in the returned transaction and commits. 404 unknown draft; 409 `space`
/// ALREADY_JOINED once the person accepted (cancel first); 400 `sections` REQUIRED. Audited.
pub async fn invite(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
    input: &PrehireInviteInput,
) -> Result<(TenantTx, PrehireSpace), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let sections = chosen(&input.sections)?;
    crate::drafts::lock_live(&mut tx, draft_id).await?;
    let company = form::read(&mut tx).await?;
    let fields: Vec<&PrehireFormField> = company
        .fields
        .iter()
        .filter(|field| sections.contains(&field.section))
        .collect();
    let codes: Vec<&str> = fields.iter().map(|field| field.code.as_str()).collect();
    let required: Vec<&str> = fields
        .iter()
        .filter(|field| field.required)
        .map(|field| field.code.as_str())
        .collect();
    let texts: Vec<&str> = sections.iter().map(|section| section.db_value()).collect();
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let live = live_of_draft(&mut tx, draft_id).await?;
    let id = match live {
        Some((_, Some(_))) => {
            return Err(conflict(
                "space",
                "ALREADY_JOINED",
                "The person has already joined; cancel his invitation first.",
            ));
        }
        Some((id, None)) => {
            sqlx::query(
                "UPDATE prehire_spaces SET sections = $3, field_codes = $4, required_codes = $5 \
                 WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tenant)
            .bind(id)
            .bind(&texts)
            .bind(&codes)
            .bind(&required)
            .execute(&mut *tx)
            .await
            .map_err(write_failed("change pre-hire space", &[]))?;
            id
        }
        None => {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO prehire_spaces (tenant_id, draft_id, sections, field_codes, required_codes, \
                 created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
            )
            .bind(tenant)
            .bind(draft_id)
            .bind(&texts)
            .bind(&codes)
            .bind(&required)
            .bind(ctx.caller.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(write_failed("open pre-hire space", &[]))?;
            for (order, paper) in (1_i32..).zip(&company.papers) {
                sqlx::query(
                    "INSERT INTO prehire_space_papers (tenant_id, space_id, name_ar, name_en, required, sort_order) \
                     VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind(tenant)
                .bind(id)
                .bind(&paper.name_ar)
                .bind(&paper.name_en)
                .bind(paper.required)
                .bind(order)
                .execute(&mut *tx)
                .await
                .map_err(write_failed("copy pre-hire paper", &[]))?;
            }
            id
        }
    };
    let after = json!({ "draft_id": draft_id, "sections": texts, "fields": codes });
    record(&mut tx, ctx, meta, SPACE_INVITE, id, after).await?;
    let space = present(&mut tx, id).await?;
    Ok((tx, space))
}

/// Needs `people.employee.write`. The draft's live space for a new link (identity resends in the
/// returned transaction). 404 without one. Audited.
pub async fn resend(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
) -> Result<(TenantTx, PrehireSpace), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    crate::drafts::lock_live(&mut tx, draft_id).await?;
    let (id, _) = live_of_draft(&mut tx, draft_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    record(&mut tx, ctx, meta, SPACE_RESEND, id, json!({})).await?;
    let space = present(&mut tx, id).await?;
    Ok((tx, space))
}

/// Needs `people.employee.write`. Closes the draft's live space: the person's access ends now
/// (membership suspended, sessions ended); what he entered stays for HR. The caller revokes the
/// open invitations (identity) in the returned transaction and commits. 404 without one. Audited.
pub async fn cancel(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
) -> Result<(TenantTx, PrehireSpace), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    crate::drafts::lock_live(&mut tx, draft_id).await?;
    let (id, _) = live_of_draft(&mut tx, draft_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    close(&mut tx, id).await?;
    record(&mut tx, ctx, meta, SPACE_CANCEL, id, json!({})).await?;
    let space = present(&mut tx, id).await?;
    Ok((tx, space))
}

// --- the draft's end (called by `drafts` in its transaction) ------------------------------------------

/// s720-5: a draft whose person has joined its space is finished only through
/// [`review::publish`], where HR decides about his sign-in. 409 `space` JOINED otherwise.
pub(crate) async fn refuse_joined(tx: &mut TenantTx, draft_id: Uuid) -> Result<(), AppError> {
    if let Some((_, Some(_))) = live_of_draft(tx, draft_id).await? {
        return Err(conflict(
            "space",
            "JOINED",
            "The new hire has joined: publish his file, or cancel his invitation, to finish.",
        ));
    }
    Ok(())
}

/// The draft was finished into `employee_id` without the person (nobody joined its live space):
/// the space becomes HIRED and its invitation stops working (the accept door wants OPEN). Audited
/// when there was one.
pub(crate) async fn hire_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
    employee_id: Uuid,
) -> Result<(), AppError> {
    let Some((id, membership)) = live_of_draft(tx, draft_id).await? else {
        return Ok(());
    };
    if membership.is_some() {
        return refuse_joined(tx, draft_id).await;
    }
    mark_hired(tx, id, employee_id, false).await?;
    let after = json!({ "employee_id": employee_id, "joined": false });
    record(tx, ctx, meta, SPACE_HIRE, id, after).await
}

/// HIRED with its employee (and the publish time when `published`).
pub(crate) async fn mark_hired(
    tx: &mut TenantTx,
    id: Uuid,
    employee_id: Uuid,
    published: bool,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE prehire_spaces SET status = 'HIRED', employee_id = $3, closed_at = now(), \
         published_at = CASE WHEN $4 THEN now() END WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(employee_id)
    .bind(published)
    .execute(&mut **tx)
    .await
    .map_err(write_failed("hire pre-hire space", &[]))?;
    Ok(())
}

/// The person's sign-in becomes the user of employee `employee_id`: his membership an ordinary
/// one (no role: he sees nothing until somebody gives him one), linked to the employee.
pub(crate) async fn link_sign_in(
    tx: &mut TenantTx,
    membership: Uuid,
    employee_id: Uuid,
) -> Result<(), AppError> {
    if access::users::prehire_to_member(tx, membership).await? {
        sqlx::query("UPDATE employees SET membership_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employee_id)
            .bind(membership)
            .execute(&mut **tx)
            .await
            .map_err(write_failed("link hired employee user", &[]))?;
    }
    Ok(())
}

/// His access ends: the pre-hire membership suspended, its sessions ended.
pub(crate) async fn end_access(tx: &mut TenantTx, membership: Uuid) -> Result<(), AppError> {
    access::users::end_prehire_access(tx, membership).await?;
    Ok(())
}

/// The draft is discarded: its live space is closed (access ended). Audited when there was one.
pub(crate) async fn discard_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    draft_id: Uuid,
) -> Result<(), AppError> {
    let Some((id, _)) = live_of_draft(tx, draft_id).await? else {
        return Ok(());
    };
    close(tx, id).await?;
    record(
        tx,
        ctx,
        meta,
        SPACE_CANCEL,
        id,
        json!({ "draft_discarded": true }),
    )
    .await
}

// --- rows ---------------------------------------------------------------------------------------------

/// The draft's live space (locked): id and the person's membership.
pub(crate) async fn live_of_draft(
    tx: &mut TenantTx,
    draft_id: Uuid,
) -> Result<Option<(Uuid, Option<Uuid>)>, AppError> {
    sqlx::query_as(
        "SELECT id, membership_id FROM prehire_spaces \
         WHERE tenant_id = $1 AND draft_id = $2 AND status IN ('OPEN', 'SUBMITTED') FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(draft_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock pre-hire space"))
}

/// CLOSED, and the person's access ended.
async fn close(tx: &mut TenantTx, id: Uuid) -> Result<(), AppError> {
    let membership: Option<Uuid> = sqlx::query_scalar(
        "UPDATE prehire_spaces SET status = 'CLOSED', closed_at = now() \
         WHERE tenant_id = $1 AND id = $2 RETURNING membership_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("close pre-hire space", &[]))?;
    if let Some(membership) = membership {
        end_access(tx, membership).await?;
    }
    Ok(())
}

/// Sorted, unique, at least one.
fn chosen(sections: &[PrehireSection]) -> Result<Vec<PrehireSection>, AppError> {
    let mut sections = sections.to_vec();
    sections.sort();
    sections.dedup();
    if sections.is_empty() {
        return Err(AppError::validation(vec![field_error(
            "sections", "REQUIRED",
        )]));
    }
    Ok(sections)
}

/// The facts of a space row the module reads.
pub(crate) struct SpaceRow {
    pub id: Uuid,
    pub draft_id: Option<Uuid>,
    pub status: PrehireStatus,
    pub membership_id: Option<Uuid>,
    pub field_codes: Vec<String>,
    pub required_codes: Vec<String>,
    pub sections: Vec<PrehireSection>,
    pub version: i32,
    pub privacy_notice_version: Option<String>,
    pub submission_enc: Option<Vec<u8>>,
    /// T-0264 S2: HR's review.
    pub accepted_sections: Vec<PrehireSection>,
    pub edited_sections: Vec<PrehireSection>,
    pub review_enc: Option<Vec<u8>>,
    pub return_note_enc: Option<Vec<u8>>,
}

/// The columns [`decode_row`] reads (each statement adds its condition). SQL text only.
macro_rules! space_columns {
    () => {
        "SELECT id, draft_id, employee_id, membership_id, status, sections, field_codes, \
         required_codes, version, submission_enc, privacy_notice_version, privacy_accepted_at, submitted_at, \
         accepted_sections, edited_sections, review_enc, return_note_enc, returned_at, published_at, \
         created_at, updated_at FROM prehire_spaces "
    };
}
pub(crate) use space_columns;

const SPACE_COLUMNS: &str = concat!(space_columns!(), "WHERE tenant_id = $1 AND id = $2");

/// The facts of space `id`; 404 when there is none.
pub(crate) async fn row_of(tx: &mut TenantTx, id: Uuid) -> Result<SpaceRow, AppError> {
    let row = sqlx::query(SPACE_COLUMNS)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read pre-hire space"))?
        .ok_or_else(AppError::not_found)?;
    decode_row(&row).map_err(query_failed("decode pre-hire space"))
}

pub(crate) fn decode_row(row: &sqlx::postgres::PgRow) -> Result<SpaceRow, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let sections_of = |column: &str| -> Result<Vec<PrehireSection>, sqlx::Error> {
        let texts: Vec<String> = row.try_get(column)?;
        let mut sections: Vec<PrehireSection> = texts
            .iter()
            .map(|text| {
                PrehireSection::from_db(text)
                    .ok_or_else(|| sqlx::Error::Decode("unknown pre-hire section".into()))
            })
            .collect::<Result<_, _>>()?;
        sections.sort();
        Ok(sections)
    };
    Ok(SpaceRow {
        id: row.try_get("id")?,
        draft_id: row.try_get("draft_id")?,
        status: PrehireStatus::from_db(&status)?,
        membership_id: row.try_get("membership_id")?,
        field_codes: row.try_get("field_codes")?,
        required_codes: row.try_get("required_codes")?,
        sections: sections_of("sections")?,
        version: row.try_get("version")?,
        privacy_notice_version: row.try_get("privacy_notice_version")?,
        submission_enc: row.try_get("submission_enc")?,
        accepted_sections: sections_of("accepted_sections")?,
        edited_sections: sections_of("edited_sections")?,
        review_enc: row.try_get("review_enc")?,
        return_note_enc: row.try_get("return_note_enc")?,
    })
}

/// The space `id` as the API shows it.
pub(crate) async fn present(tx: &mut TenantTx, id: Uuid) -> Result<PrehireSpace, AppError> {
    let row = sqlx::query(SPACE_COLUMNS)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read pre-hire space"))?
        .ok_or_else(AppError::not_found)?;
    let facts = decode_row(&row).map_err(query_failed("decode pre-hire space"))?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let instant: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(instant.map(Timestamp::from))
    };
    let decode = || -> Result<_, sqlx::Error> {
        let created: DateTime<Utc> = row.try_get("created_at")?;
        let updated: DateTime<Utc> = row.try_get("updated_at")?;
        Ok((
            row.try_get::<Option<Uuid>, _>("draft_id")?,
            row.try_get::<Option<Uuid>, _>("employee_id")?,
            at("privacy_accepted_at")?,
            at("submitted_at")?,
            (at("returned_at")?, at("published_at")?),
            Timestamp::from(created),
            Timestamp::from(updated),
        ))
    };
    let (
        draft_id,
        employee_id,
        privacy_accepted_at,
        submitted_at,
        (returned_at, published_at),
        created_at,
        updated_at,
    ) = decode().map_err(query_failed("decode pre-hire space"))?;
    let fields = facts
        .field_codes
        .iter()
        .filter_map(|code| {
            form::section_of(code).map(|section| PrehireFormField {
                code: code.clone(),
                section,
                required: facts.required_codes.contains(code),
            })
        })
        .collect();
    let papers = if facts.sections.contains(&PrehireSection::Papers) {
        papers::of_space(tx, id).await?
    } else {
        Vec::new()
    };
    Ok(PrehireSpace {
        id,
        draft_id,
        employee_id,
        status: facts.status,
        sections: facts.sections,
        fields,
        papers,
        joined: facts.membership_id.is_some(),
        privacy_notice_version: PRIVACY_NOTICE_VERSION.to_owned(),
        privacy_accepted_version: facts.privacy_notice_version,
        privacy_accepted_at,
        submitted_at,
        returned_at,
        published_at,
        version: facts.version,
        created_at,
        updated_at,
    })
}

pub(crate) async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    after: Value,
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: ENTITY_TYPE,
        entity_id: Some(id),
        before: None,
        after: Some(after),
    };
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        event,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_are_sorted_unique_and_at_least_one() {
        assert_eq!(
            chosen(&[
                PrehireSection::Papers,
                PrehireSection::Personal,
                PrehireSection::Papers
            ])
            .unwrap(),
            [PrehireSection::Personal, PrehireSection::Papers]
        );
        assert!(chosen(&[]).is_err());
    }

    #[test]
    fn statuses_round_trip_and_only_open_and_submitted_are_live() {
        for (text, status) in [
            ("OPEN", PrehireStatus::Open),
            ("SUBMITTED", PrehireStatus::Submitted),
            ("HIRED", PrehireStatus::Hired),
            ("CLOSED", PrehireStatus::Closed),
        ] {
            assert_eq!(PrehireStatus::from_db(text).unwrap(), status);
            assert_eq!(
                status.is_live(),
                matches!(status, PrehireStatus::Open | PrehireStatus::Submitted)
            );
        }
    }
}
