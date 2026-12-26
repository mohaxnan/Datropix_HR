//! The new hire fills his own file (card T-0264 S1). Thin HTTP layer over `people::prehire` (the
//! space, its form and the person's entries) and `identity` (the pre-hire invitation, sent in the
//! people transaction so both commit together):
//!
//! - HR, `people.employee.write` over the whole company: the company's form
//!   (`/v1/people/prehire-form`) and, per employee draft, the space and its invitation
//!   (`/v1/people/employee-drafts/{draft_id}/prehire*`: status, invite, resend, cancel). Sending
//!   needs sign-in configured (503).
//! - HR's review of a sent file (S2, `people::prehire::review`): the review per section, a decision
//!   per section, send back with a reason, publish (finishes the draft with the accepted values);
//!   and the papers an employee brought (`/v1/people/employees/{employee_id}/hire-papers`).
//! - The new hire, signed in through his invitation: `/v1/prehire/me*` (his space, the privacy
//!   notice, save, send) and the files of his papers through `/v1/files`. A pre-hire session
//!   reaches nothing else (`crate::middleware::PREHIRE_ALLOWED`).

use std::sync::Arc;

use access::{Caller, Principal};
use axum::extract::State;
use axum::http::StatusCode;
use identity::{Identity, InviteView, RequestInfo};
use kernel::{AppError, ErrorCode};
use people::employees::Employee;
use people::prehire::form::{PrehireForm, PrehireFormInput};
use people::prehire::own::{PrehireOwn, PrehirePrivacyInput, PrehireSaveInput, PrehireSubmitInput};
use people::prehire::review::{
    PrehirePublishInput, PrehireReturnInput, PrehireReview, PrehireSectionInput,
};
use people::prehire::{PrehireInviteInput, PrehirePaper, PrehireSection, PrehireSpace};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;
use crate::routes::people::EmployeePath;
use crate::routes::people_file::DraftPath;

fn caller(state: &AppState, principal: Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

fn ctx<'a>(state: &'a AppState, caller: &'a Caller<'a>) -> people::Ctx<'a> {
    people::Ctx {
        database: &state.database,
        keyring: state.keyring.as_deref(),
        caller,
    }
}

fn identity(state: &AppState) -> Result<Arc<Identity>, ApiError> {
    state.identity.clone().ok_or_else(|| {
        ApiError(AppError::new(
            ErrorCode::ServiceUnavailable,
            "Sign-in is not configured.",
        ))
    })
}

fn info(meta: &Meta) -> RequestInfo {
    RequestInfo {
        request_id: meta.0.request_id,
        source: meta.0.ip,
    }
}

/// A draft's pre-hire space and its newest invitation.
#[derive(Debug, Serialize, ToSchema)]
pub struct PrehireStatusResponse {
    /// Null when the draft was never sent to its person.
    #[schema(required = true)]
    pub space: Option<PrehireSpace>,
    /// The newest invitation of the space (state PENDING / EXPIRED / ACCEPTED / REVOKED); null
    /// when there is none or sign-in is not configured.
    #[schema(required = true)]
    pub invite: Option<InviteView>,
}

/// The space and the invitation that was just sent, resent or revoked.
#[derive(Debug, Serialize, ToSchema)]
pub struct PrehireInviteResponse {
    pub space: PrehireSpace,
    #[schema(required = true)]
    pub invite: Option<InviteView>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PrehireSectionPath {
    pub draft_id: uuid::Uuid,
    /// The section decided.
    #[param(inline)]
    pub section: PrehireSection,
}

/// The papers an employee brought with his pre-hire file.
#[derive(Debug, Serialize, ToSchema)]
pub struct PrehirePaperList {
    /// Their files: `/v1/files` with `owner_type` `employee_hire_paper` and `owner_id` the paper id.
    pub items: Vec<PrehirePaper>,
}

// --- the company's form ---------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/prehire-form",
    tag = "people",
    operation_id = "getPrehireForm",
    responses(
        (status = 200, description = "What a new hire fills himself: the company's fields (or the built-in ones) and papers.", body = PrehireForm),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_prehire_form(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<PrehireForm>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::form::get(&ctx(&state, &caller)).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/prehire-form",
    tag = "people",
    operation_id = "updatePrehireForm",
    request_body = PrehireFormInput,
    responses(
        (status = 200, description = "The saved form. Spaces already sent keep the form they got.", body = PrehireForm),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_prehire_form(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PrehireFormInput>,
) -> Result<ApiJson<PrehireForm>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::form::update(&ctx(&state, &caller), &meta, &input).await?,
    ))
}

// --- HR, per draft -------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/employee-drafts/{draft_id}/prehire",
    tag = "people",
    operation_id = "getPrehireStatus",
    params(DraftPath),
    responses(
        (status = 200, description = "The draft's pre-hire space (live one first) and its newest invitation; never the person's values.", body = PrehireStatusResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_prehire_status(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<DraftPath>,
) -> Result<ApiJson<PrehireStatusResponse>, ApiError> {
    let caller = caller(&state, principal);
    let (mut tx, space) = people::prehire::status(&ctx(&state, &caller), path.draft_id).await?;
    let invite = match (&space, state.identity.as_ref()) {
        (Some(space), Some(identity)) => identity.prehire_invite_of(&mut tx, space.id).await?,
        _ => None,
    };
    tx.commit().await.map_err(AppError::from)?;
    Ok(ApiJson(PrehireStatusResponse { space, invite }))
}

#[utoipa::path(
    post,
    path = "/v1/people/employee-drafts/{draft_id}/prehire/invite",
    tag = "people",
    operation_id = "invitePrehire",
    params(DraftPath),
    request_body = PrehireInviteInput,
    responses(
        (status = 201, description = "The space is open and the invitation sent (48 hours). An open invitation of the same space is replaced; another open invitation to the address: 409 INVITE_OPEN; the person already joined: 409 ALREADY_JOINED.", body = PrehireInviteResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn invite_prehire(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiPath(path): ApiPath<DraftPath>,
    ApiJson(input): ApiJson<PrehireInviteInput>,
) -> Result<(StatusCode, ApiJson<PrehireInviteResponse>), ApiError> {
    let identity = identity(&state)?;
    let caller = caller(&state, principal);
    let (mut tx, space) =
        people::prehire::invite(&ctx(&state, &caller), &meta.0, path.draft_id, &input).await?;
    let invite = identity
        .prehire_invite_in(&mut tx, &principal, &input.email, space.id, info(&meta))
        .await?;
    tx.commit().await.map_err(AppError::from)?;
    Ok((
        StatusCode::CREATED,
        ApiJson(PrehireInviteResponse {
            space,
            invite: Some(invite),
        }),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employee-drafts/{draft_id}/prehire/resend",
    tag = "people",
    operation_id = "resendPrehireInvite",
    params(DraftPath),
    responses(
        (status = 201, description = "A new link (48 hours) to the same address; the open one stops working. Accepted already: 409 INVITE_ACCEPTED.", body = PrehireInviteResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn resend_prehire_invite(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiPath(path): ApiPath<DraftPath>,
) -> Result<(StatusCode, ApiJson<PrehireInviteResponse>), ApiError> {
    let identity = identity(&state)?;
    let caller = caller(&state, principal);
    let (mut tx, space) =
        people::prehire::resend(&ctx(&state, &caller), &meta.0, path.draft_id).await?;
    let invite = identity
        .prehire_resend_in(&mut tx, &principal, space.id, info(&meta))
        .await?;
    tx.commit().await.map_err(AppError::from)?;
    Ok((
        StatusCode::CREATED,
        ApiJson(PrehireInviteResponse {
            space,
            invite: Some(invite),
        }),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employee-drafts/{draft_id}/prehire/cancel",
    tag = "people",
    operation_id = "cancelPrehire",
    params(DraftPath),
    responses(
        (status = 200, description = "The space is closed: open invitations stop working and the person's access ends now. What he entered stays for HR.", body = PrehireInviteResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_prehire(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiPath(path): ApiPath<DraftPath>,
) -> Result<ApiJson<PrehireInviteResponse>, ApiError> {
    let identity = identity(&state)?;
    let caller = caller(&state, principal);
    let (mut tx, space) =
        people::prehire::cancel(&ctx(&state, &caller), &meta.0, path.draft_id).await?;
    identity
        .prehire_revoke_in(&mut tx, &principal, space.id, info(&meta))
        .await?;
    let invite = identity.prehire_invite_of(&mut tx, space.id).await?;
    tx.commit().await.map_err(AppError::from)?;
    Ok(ApiJson(PrehireInviteResponse { space, invite }))
}

// --- HR's review (S2) ---------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/employee-drafts/{draft_id}/prehire/review",
    tag = "people",
    operation_id = "getPrehireReview",
    params(DraftPath),
    responses(
        (status = 200, description = "The sent file per section: his values, HR's reviewed values, the draft's values, and HR's decisions. Not sent yet: 409 NOT_SUBMITTED.", body = PrehireReview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_prehire_review(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DraftPath>,
) -> Result<ApiJson<PrehireReview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::review::get(&ctx(&state, &caller), &meta, path.draft_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/employee-drafts/{draft_id}/prehire/review/{section}",
    tag = "people",
    operation_id = "decidePrehireSection",
    params(PrehireSectionPath),
    request_body = PrehireSectionInput,
    responses(
        (status = 200, description = "The review with this section's decision (accepted or not, HR's values or his).", body = PrehireReview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_prehire_section(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PrehireSectionPath>,
    ApiJson(input): ApiJson<PrehireSectionInput>,
) -> Result<ApiJson<PrehireReview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::review::decide(
            &ctx(&state, &caller),
            &meta,
            path.draft_id,
            path.section,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employee-drafts/{draft_id}/prehire/return",
    tag = "people",
    operation_id = "returnPrehire",
    params(DraftPath),
    request_body = PrehireReturnInput,
    responses(
        (status = 200, description = "The file is back with the new hire (OPEN): he sees the reason, changes and sends again. HR's review is dropped.", body = PrehireSpace),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn return_prehire(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DraftPath>,
    ApiJson(input): ApiJson<PrehireReturnInput>,
) -> Result<ApiJson<PrehireSpace>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::review::send_back(&ctx(&state, &caller), &meta, path.draft_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employee-drafts/{draft_id}/prehire/publish",
    tag = "people",
    operation_id = "publishPrehire",
    params(DraftPath),
    request_body = PrehirePublishInput,
    responses(
        (status = 201, description = "The new employee: the draft finished with the accepted values, the rest of them and the accepted papers on his file; the draft is gone.", body = Employee),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn publish_prehire(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DraftPath>,
    ApiJson(input): ApiJson<PrehirePublishInput>,
) -> Result<(StatusCode, ApiJson<Employee>), ApiError> {
    let caller = caller(&state, principal);
    let employee =
        people::prehire::review::publish(&ctx(&state, &caller), &meta, path.draft_id, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(employee)))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/hire-papers",
    tag = "people",
    operation_id = "listEmployeeHirePapers",
    params(EmployeePath),
    responses(
        (status = 200, description = "The papers the employee brought with his pre-hire file, with their files on his file; empty when none.", body = PrehirePaperList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_hire_papers(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<PrehirePaperList>, ApiError> {
    let caller = caller(&state, principal);
    let items =
        people::prehire::papers::of_employee(&ctx(&state, &caller), path.employee_id).await?;
    Ok(ApiJson(PrehirePaperList { items }))
}

// --- the new hire ---------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/prehire/me",
    tag = "prehire",
    operation_id = "getOwnPrehire",
    responses(
        (status = 200, description = "Your pre-hire space and what you entered so far. 404 when you have none.", body = PrehireOwn),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_own_prehire(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<PrehireOwn>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::own::get(&ctx(&state, &caller)).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/prehire/me/privacy",
    tag = "prehire",
    operation_id = "acceptOwnPrehirePrivacy",
    request_body = PrehirePrivacyInput,
    responses(
        (status = 200, description = "Your acceptance of this notice version is recorded with its time.", body = PrehireOwn),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn accept_own_prehire_privacy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PrehirePrivacyInput>,
) -> Result<ApiJson<PrehireOwn>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::own::accept_privacy(&ctx(&state, &caller), &meta, &input).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/prehire/me/submission",
    tag = "prehire",
    operation_id = "saveOwnPrehire",
    request_body = PrehireSaveInput,
    responses(
        (status = 200, description = "Saved (not sent): continue later. Only the fields of your form.", body = PrehireOwn),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn save_own_prehire(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PrehireSaveInput>,
) -> Result<ApiJson<PrehireOwn>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::own::save(&ctx(&state, &caller), &meta, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/prehire/me/submit",
    tag = "prehire",
    operation_id = "submitOwnPrehire",
    request_body = PrehireSubmitInput,
    responses(
        (status = 200, description = "Sent to HR; no more changes until HR answers. Missing required fields or papers: 400 naming each.", body = PrehireOwn),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_own_prehire(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PrehireSubmitInput>,
) -> Result<ApiJson<PrehireOwn>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::prehire::own::submit(&ctx(&state, &caller), &meta, &input).await?,
    ))
}
