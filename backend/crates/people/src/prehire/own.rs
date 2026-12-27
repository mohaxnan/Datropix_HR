//! The new hire's own side: his space and his entries. The ONLY key is the caller's membership:
//! the space linked to it while it is OPEN or SUBMITTED. No permission is read (a pre-hire
//! membership holds no role), and nothing else is reachable from here: another space, a draft, an
//! employee. Anybody else (a member of the company) has no space and gets 404.
//!
//! Before he enters anything he accepts the privacy notice of the current version (recorded with
//! its time). Saving replaces his whole submission (sealed, version-checked); sending checks the
//! required fields and papers (each required paper needs a file that passed the files check) and
//! closes it for changes until HR answers (S2). When HR sends the file back he sees HR's reason and
//! may change and send it again; HR's own edits of his values ([`super::review`]) are never shown
//! here.

use audit::RequestMeta;
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::data::{self, MAX_BYTES, PrehireData};
use super::{
    PRIVACY_ACCEPT, PRIVACY_NOTICE_VERSION, PrehireSection, PrehireSpace, PrehireStatus,
    RETURN_NOTE, SUBMISSION, SUBMISSION_SAVE, SUBMISSION_SEND, SpaceRow, decode_row, papers,
    present, record, space_columns,
};
use crate::Ctx;
use crate::common::{conflict, field_error, query_failed, write_failed};

/// His space with what he entered so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehireOwn {
    pub space: PrehireSpace,
    pub data: PrehireData,
    /// HR sent his file back (T-0264 S2): the reason, while he may change it again; null otherwise.
    pub returned: Option<PrehireReturned>,
    /// The company's display name (`company.display_name_ar`) that the privacy notice names as the
    /// one who collects his data; null while the company has not set it.
    pub company_name_ar: Option<String>,
    /// `company.display_name_en`; null while the company has not set it.
    pub company_name_en: Option<String>,
}

/// Why HR sent the file back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrehireReturned {
    /// HR's words, as written.
    pub reason: String,
    pub returned_at: kernel::Timestamp,
}

/// "I have read the privacy notice" for the version shown.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehirePrivacyInput {
    /// The version that was shown (`space.privacy_notice_version`); 409 NOTICE_CHANGED otherwise.
    pub version: String,
}

/// Full replace of his entries.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehireSaveInput {
    /// `space.version` as read; 409 `version` CHANGED when it moved meanwhile.
    pub version: i32,
    pub data: PrehireData,
}

/// Send the file to HR.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PrehireSubmitInput {
    /// `space.version` as read.
    pub version: i32,
}

/// His space. 404 when the caller has none (or it is hired or closed).
pub async fn get(ctx: &Ctx<'_>) -> Result<PrehireOwn, AppError> {
    let mut tx = begin(ctx).await?;
    let row = mine(&mut tx, ctx, false).await?;
    let own = view(&mut tx, ctx, &row).await?;
    tx.commit().await?;
    Ok(own)
}

/// Records that he read the notice of the current version (once; again only for a new version).
pub async fn accept_privacy(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &PrehirePrivacyInput,
) -> Result<PrehireOwn, AppError> {
    let mut tx = begin(ctx).await?;
    let row = mine(&mut tx, ctx, true).await?;
    if input.version != PRIVACY_NOTICE_VERSION {
        return Err(conflict(
            "version",
            "NOTICE_CHANGED",
            "The privacy notice has changed; read it again.",
        ));
    }
    if row.privacy_notice_version.as_deref() != Some(PRIVACY_NOTICE_VERSION) {
        sqlx::query(
            "UPDATE prehire_spaces SET privacy_notice_version = $3, privacy_accepted_at = now() \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(row.id)
        .bind(PRIVACY_NOTICE_VERSION)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("accept pre-hire notice", &[]))?;
        let after = json!({ "version": PRIVACY_NOTICE_VERSION });
        record(&mut tx, ctx, meta, PRIVACY_ACCEPT, row.id, after).await?;
    }
    let row = mine(&mut tx, ctx, false).await?;
    let own = view(&mut tx, ctx, &row).await?;
    tx.commit().await?;
    Ok(own)
}

/// Replaces his entries. Only while OPEN (409 `space` SUBMITTED), after the notice (409 `privacy`
/// NOT_ACCEPTED); 400 for a field that is not on his form or a wrong value. Audited (field names).
pub async fn save(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &PrehireSaveInput,
) -> Result<PrehireOwn, AppError> {
    let mut tx = begin(ctx).await?;
    let row = mine(&mut tx, ctx, true).await?;
    may_change(&row, input.version)?;
    let clean = data::validate(&mut tx, &input.data, &row.field_codes).await?;
    let payload = serde_json::to_string(&clean).map_err(|_| AppError::internal())?;
    if payload.len() > MAX_BYTES {
        return Err(AppError::validation(vec![field_error("data", "TOO_LONG")]));
    }
    let before = entries(&mut tx, ctx, &row).await?;
    let sealed = SUBMISSION
        .seal_opt(ctx.keyring, &mut tx, row.id, Some(&payload))
        .await?;
    sqlx::query(
        "UPDATE prehire_spaces SET submission_enc = $3, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(row.id)
    .bind(sealed)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("save pre-hire submission", &[]))?;
    let fields = data::changed_codes(&before, &clean)?;
    if !fields.is_empty() {
        record(
            &mut tx,
            ctx,
            meta,
            SUBMISSION_SAVE,
            row.id,
            json!({ "fields": fields }),
        )
        .await?;
    }
    let row = mine(&mut tx, ctx, false).await?;
    let own = view(&mut tx, ctx, &row).await?;
    tx.commit().await?;
    Ok(own)
}

/// Sends his file to HR: every required field filled (400 `<code>` REQUIRED) and, when papers are
/// asked, every required paper with a file that passed the check (400 `papers.<id>` REQUIRED, or
/// BEING_CHECKED while the check runs). Then SUBMITTED: no more changes. Audited.
pub async fn submit(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &PrehireSubmitInput,
) -> Result<PrehireOwn, AppError> {
    let mut tx = begin(ctx).await?;
    let row = mine(&mut tx, ctx, true).await?;
    may_change(&row, input.version)?;
    let entered = entries(&mut tx, ctx, &row).await?;
    let mut problems: Vec<kernel::FieldError> = data::missing(&entered, &row.required_codes)?
        .into_iter()
        .map(|code| field_error(code, "REQUIRED"))
        .collect();
    if row.sections.contains(&PrehireSection::Papers) {
        for paper in papers::of_space(&mut tx, row.id).await? {
            let clean = paper.files.usable - paper.files.being_checked;
            if paper.required && clean < 1 {
                let code = if paper.files.being_checked > 0 {
                    "BEING_CHECKED"
                } else {
                    "REQUIRED"
                };
                problems.push(field_error(format!("papers.{}", paper.id), code));
            }
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    // A file sent with nothing saved (papers only) is stored too: a sent file has its submission (d720-2).
    let stored = match row.submission_enc.clone() {
        Some(sealed) => sealed,
        None => {
            let payload = serde_json::to_string(&entered).map_err(|_| AppError::internal())?;
            SUBMISSION
                .seal_opt(ctx.keyring, &mut tx, row.id, Some(&payload))
                .await?
                .ok_or_else(AppError::internal)?
        }
    };
    sqlx::query(
        "UPDATE prehire_spaces SET status = 'SUBMITTED', submitted_at = now(), submission_enc = $3, \
         version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(row.id)
    .bind(stored)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("submit pre-hire space", &[]))?;
    let filled = data::filled_codes(&entered)?;
    record(
        &mut tx,
        ctx,
        meta,
        SUBMISSION_SEND,
        row.id,
        json!({ "fields": filled }),
    )
    .await?;
    let row = mine(&mut tx, ctx, false).await?;
    let own = view(&mut tx, ctx, &row).await?;
    tx.commit().await?;
    Ok(own)
}

/// The space of membership `membership_id` while it is live: for the files of his papers.
pub(crate) async fn live_space_of(
    tx: &mut TenantTx,
    membership_id: Uuid,
) -> Result<Option<SpaceRow>, AppError> {
    const OWN_SPACE: &str = concat!(
        space_columns!(),
        "WHERE tenant_id = $1 AND membership_id = $2"
    );
    let row = sqlx::query(OWN_SPACE)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(membership_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find own pre-hire space"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let facts = decode_row(&row).map_err(query_failed("decode own pre-hire space"))?;
    Ok(facts.status.is_live().then_some(facts))
}

/// The caller's tenant transaction (no permission: the key is his own membership).
async fn begin(ctx: &Ctx<'_>) -> Result<TenantTx, AppError> {
    Ok(ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?)
}

/// His live space (locked when `lock`); 404 without one.
async fn mine(tx: &mut TenantTx, ctx: &Ctx<'_>, lock: bool) -> Result<SpaceRow, AppError> {
    let membership = ctx.caller.principal.membership_id;
    if lock {
        sqlx::query(
            "SELECT id FROM prehire_spaces WHERE tenant_id = $1 AND membership_id = $2 FOR UPDATE",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(membership)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("lock own pre-hire space"))?;
    }
    live_space_of(tx, membership)
        .await?
        .ok_or_else(AppError::not_found)
}

/// Changes need OPEN, the current notice accepted and the version he read.
fn may_change(row: &SpaceRow, version: i32) -> Result<(), AppError> {
    if row.status != PrehireStatus::Open {
        return Err(conflict(
            "space",
            "SUBMITTED",
            "Your file was sent; wait for HR's answer.",
        ));
    }
    if row.privacy_notice_version.as_deref() != Some(PRIVACY_NOTICE_VERSION) {
        return Err(conflict(
            "privacy",
            "NOT_ACCEPTED",
            "Read and accept the privacy notice first.",
        ));
    }
    if row.version != version {
        return Err(conflict(
            "version",
            "CHANGED",
            "Your file was saved elsewhere meanwhile; load it again.",
        ));
    }
    Ok(())
}

/// His entries so far (empty before the first save).
async fn entries(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    row: &SpaceRow,
) -> Result<PrehireData, AppError> {
    let Some(payload) = SUBMISSION
        .open_opt(ctx.keyring, tx, row.id, row.submission_enc.as_deref())
        .await?
    else {
        return Ok(PrehireData::default());
    };
    serde_json::from_str(&payload).map_err(|_| {
        // The parser's message may quote the content.
        tracing::error!("a stored pre-hire submission does not parse");
        AppError::internal()
    })
}

async fn view(tx: &mut TenantTx, ctx: &Ctx<'_>, row: &SpaceRow) -> Result<PrehireOwn, AppError> {
    let data = entries(tx, ctx, row).await?;
    let space = present(tx, row.id).await?;
    let (name_ar, name_en) = tenancy::settings::company_display_names(tx).await?;
    let set = |name: String| (!name.is_empty()).then_some(name);
    let returned = match (space.returned_at, row.status) {
        (Some(returned_at), PrehireStatus::Open) => RETURN_NOTE
            .open_opt(ctx.keyring, tx, row.id, row.return_note_enc.as_deref())
            .await?
            .map(|reason| PrehireReturned {
                reason,
                returned_at,
            }),
        _ => None,
    };
    Ok(PrehireOwn {
        space,
        data,
        returned,
        company_name_ar: set(name_ar),
        company_name_en: set(name_en),
    })
}
