//! The invitation tracker (card T-0264 S4), `/v1/people/invitations*`. The composition of two
//! modules, as for the pre-hire routes: `people::invitations` knows the people the caller may read
//! and decides what a bulk action may do with each row; `identity` owns the invitations and says
//! where each stands. Nothing is sent here by a second path: a row is sent, sent again or
//! cancelled by the same functions as `/v1/access/invites*` and
//! `/v1/people/employee-drafts/{draft_id}/prehire/*`, each in its own transaction, with their
//! rights (`platform.role.assign` and grant ≤ own; `people.employee.write`) and their audit rows.
//!
//! Reading needs `people.employee.read` at any scope. A bulk action also needs one of the two
//! rights above (403 otherwise); a row whose own right the caller lacks answers FAILED FORBIDDEN.
//! Sending needs sign-in configured (503) only when a row is really sent.

use std::sync::Arc;

use access::{Caller, Principal, ROLE_ASSIGN};
use axum::extract::State;
use identity::{Identity, InviteCreateInput, InviteKind, InviteState, RequestInfo};
use kernel::{AppError, ErrorCode, PageRequest};
use people::invitations::{
    InvitationAction, InvitationBulkInput, InvitationBulkResult, InvitationCounts,
    InvitationFilter, InvitationKind, InvitationOutcome, InvitationPage, InvitationReader,
    InvitationResult, InvitationSendInput, InvitationStanding, InvitationState, InvitationStep,
    InvitationTarget, InviteFact,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::AppState;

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

fn info(meta: &Meta) -> RequestInfo {
    RequestInfo {
        request_id: meta.0.request_id,
        source: meta.0.ip,
    }
}

/// Filters and paging of the invitation tracker. Every filter is optional (combined with AND).
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct InvitationQuery {
    /// Only people in this state. Omitted: everybody who has not accepted (NEVER_INVITED, WAITING,
    /// EXPIRED).
    #[param(inline)]
    pub state: Option<InvitationState>,
    /// Only people of this org unit or any unit below it.
    pub org_unit_id: Option<Uuid>,
    /// Only employees of this work location (a draft has none).
    pub work_location_id: Option<Uuid>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

impl InvitationQuery {
    fn filter(&self) -> InvitationFilter {
        InvitationFilter {
            state: self.state,
            org_unit_id: self.org_unit_id,
            work_location_id: self.work_location_id,
        }
    }
}

/// Where the company's invitations stand, as `people::invitations` takes them.
async fn facts(tx: &mut db::TenantTx) -> Result<Vec<InviteFact>, AppError> {
    let standings = identity::invite_standings_in(tx).await?;
    Ok(standings
        .into_iter()
        .map(|standing| InviteFact {
            id: standing.id,
            kind: match standing.kind {
                InviteKind::Member => InvitationKind::Member,
                InviteKind::Prehire => InvitationKind::Prehire,
            },
            email: standing.email,
            prehire_space_id: standing.prehire_space_id,
            standing: match standing.state {
                InviteState::Pending => InvitationStanding::Pending,
                InviteState::Expired => InvitationStanding::Expired,
                InviteState::Accepted => InvitationStanding::Accepted,
                InviteState::Revoked => InvitationStanding::Revoked,
            },
            sent_at: standing.created_at,
            expires_at: standing.expires_at,
        })
        .collect())
}

#[utoipa::path(
    get,
    path = "/v1/people/invitations",
    tag = "people",
    operation_id = "listInvitations",
    params(InvitationQuery),
    responses(
        (status = 200, description = "A page of the people of the company by where their invitation to sign in stands: the live employee drafts first (only for a reader with people.employee.write for the whole company), then the ACTIVE employees by employee code. Without `state`: everybody who has not accepted. Needs people.employee.read at any scope: a reader of some employees gets only those (`limited`).", body = InvitationPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_invitations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<InvitationQuery>,
) -> Result<ApiJson<InvitationPage>, ApiError> {
    let filter = query.filter();
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    let ctx = ctx(&state, &caller);
    let (mut tx, reader) = people::invitations::open(&ctx).await?;
    let facts = facts(&mut tx).await?;
    let found = people::invitations::list(&mut tx, &ctx, &reader, &facts, &filter, &page).await?;
    tx.commit().await.map_err(AppError::from)?;
    Ok(ApiJson(found))
}

#[utoipa::path(
    get,
    path = "/v1/people/invitations/counts",
    tag = "people",
    operation_id = "countInvitations",
    params(InvitationQuery),
    responses(
        (status = 200, description = "How many people stand in each state among those the org unit and work location filters find; each number is the length of the list filtered by that state. `state`, `limit` and `cursor` are ignored. Needs people.employee.read at any scope; counts only the people the reader may read (`limited`).", body = InvitationCounts),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn count_invitations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<InvitationQuery>,
) -> Result<ApiJson<InvitationCounts>, ApiError> {
    let filter = query.filter();
    let caller = caller(&state, principal);
    let ctx = ctx(&state, &caller);
    let (mut tx, reader) = people::invitations::open(&ctx).await?;
    let facts = facts(&mut tx).await?;
    let counts = people::invitations::counts(&mut tx, &ctx, &reader, &facts, &filter).await?;
    tx.commit().await.map_err(AppError::from)?;
    Ok(ApiJson(counts))
}

/// What a bulk action found before it changes anything.
struct Plan {
    targets: Vec<InvitationTarget>,
    /// The caller may send, re-send and cancel company invitations (`platform.role.assign`).
    may_invite: bool,
}

/// The chosen rows and what `action` does with each. 403 unless the caller may read the tracker
/// and holds one of the rights a bulk action works with.
async fn plan(
    ctx: &people::Ctx<'_>,
    action: InvitationAction,
    ids: &[Uuid],
) -> Result<Plan, AppError> {
    let (mut tx, reader): (_, InvitationReader) = people::invitations::open(ctx).await?;
    let may_invite = match ctx.caller.require(&mut tx, ROLE_ASSIGN).await {
        Ok(()) => true,
        Err(error) if error.code == ErrorCode::Forbidden => false,
        Err(error) => return Err(error),
    };
    if !may_invite && !reader.sees_drafts() {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "You do not have permission to send or cancel invitations.",
        ));
    }
    let facts = facts(&mut tx).await?;
    let targets = people::invitations::targets(&mut tx, ctx, &reader, &facts, action, ids).await?;
    tx.commit().await?;
    Ok(Plan {
        targets,
        may_invite,
    })
}

/// The code of a row that was tried and refused: never a message, never a value.
fn failure_code(error: &AppError) -> String {
    match error.code {
        ErrorCode::Forbidden => "FORBIDDEN".to_owned(),
        ErrorCode::NotFound => "NOT_FOUND".to_owned(),
        ErrorCode::ServiceUnavailable => "DELIVERY_FAILED".to_owned(),
        ErrorCode::Conflict | ErrorCode::ValidationFailed => error
            .details
            .first()
            .map_or_else(|| "REFUSED".to_owned(), |detail| detail.code.clone()),
        _ => "FAILED".to_owned(),
    }
}

/// Runs one row through the function of the route that does the same for a single invitation.
async fn run_step(
    state: &AppState,
    identity: &Identity,
    caller: &Caller<'_>,
    meta: &Meta,
    role_codes: &[String],
    step: InvitationStep,
) -> Result<(), AppError> {
    let ctx = ctx(state, caller);
    match step {
        InvitationStep::InviteMember { email } => {
            let input = InviteCreateInput {
                email: email.into_inner(),
                role_codes: role_codes.to_vec(),
                kind: None,
            };
            identity.create_invite(caller, &input, info(meta)).await?;
        }
        InvitationStep::ResendMember { invite_id } => {
            identity
                .resend_invite(caller, invite_id, info(meta))
                .await?;
        }
        InvitationStep::RevokeMember { invite_id } => {
            identity
                .revoke_invite(caller, invite_id, info(meta))
                .await?;
        }
        InvitationStep::ResendPrehire { draft_id } => {
            let (mut tx, space) = people::prehire::resend(&ctx, &meta.0, draft_id).await?;
            identity
                .prehire_resend_in(&mut tx, &caller.principal, space.id, info(meta))
                .await?;
            tx.commit().await?;
        }
        InvitationStep::CancelPrehire { draft_id } => {
            let (mut tx, space) = people::prehire::cancel(&ctx, &meta.0, draft_id).await?;
            identity
                .prehire_revoke_in(&mut tx, &caller.principal, space.id, info(meta))
                .await?;
            tx.commit().await?;
        }
    }
    Ok(())
}

/// One bulk action: plans every row, then runs the rows that have a step, one transaction each.
async fn bulk(
    state: &AppState,
    principal: Principal,
    meta: &Meta,
    action: InvitationAction,
    ids: &[Uuid],
    role_codes: &[String],
) -> Result<InvitationBulkResult, ApiError> {
    let caller = caller(state, principal);
    let plan = plan(&ctx(state, &caller), action, ids).await?;
    let identity: Option<Arc<Identity>> = state.identity.clone();
    if identity.is_none() && plan.targets.iter().any(|target| target.step.is_ok()) {
        return Err(ApiError(AppError::new(
            ErrorCode::ServiceUnavailable,
            "Sign-in is not configured.",
        )));
    }
    let mut results = Vec::with_capacity(plan.targets.len());
    for target in plan.targets {
        let (outcome, code) = match (target.step, identity.as_deref()) {
            (Err(code), _) => (InvitationOutcome::Skipped, Some(code.to_owned())),
            (Ok(step), Some(identity)) => {
                let company_invitation = matches!(
                    step,
                    InvitationStep::InviteMember { .. }
                        | InvitationStep::ResendMember { .. }
                        | InvitationStep::RevokeMember { .. }
                );
                if company_invitation && !plan.may_invite {
                    (InvitationOutcome::Failed, Some("FORBIDDEN".to_owned()))
                } else {
                    match run_step(state, identity, &caller, meta, role_codes, step).await {
                        Ok(()) => (InvitationOutcome::Done, None),
                        Err(error) => (InvitationOutcome::Failed, Some(failure_code(&error))),
                    }
                }
            }
            (Ok(_), None) => (InvitationOutcome::Failed, Some("FAILED".to_owned())),
        };
        results.push(InvitationResult {
            id: target.id,
            outcome,
            code,
        });
    }
    Ok(InvitationBulkResult::of(results))
}

#[utoipa::path(
    post,
    path = "/v1/people/invitations/send",
    tag = "people",
    operation_id = "sendInvitations",
    request_body = InvitationSendInput,
    responses(
        (status = 200, description = "One result per chosen row, in the order asked, and the totals. An employee who is NEVER_INVITED or EXPIRED gets a company invitation to his work e-mail with `role_codes` (48 hours), exactly as `POST /v1/access/invites` sends it. Skipped with a code: accepted rows, rows with an open invitation, rows without a work e-mail, drafts (their first invitation is sent from the draft), and ids that are not rows within the caller's reach (NOT_FOUND).", body = InvitationBulkResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn send_invitations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiJson(input): ApiJson<InvitationSendInput>,
) -> Result<ApiJson<InvitationBulkResult>, ApiError> {
    let action = InvitationAction::Send;
    Ok(ApiJson(
        bulk(
            &state,
            principal,
            &meta,
            action,
            &input.ids,
            &input.role_codes,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/invitations/resend",
    tag = "people",
    operation_id = "resendInvitations",
    request_body = InvitationBulkInput,
    responses(
        (status = 200, description = "One result per chosen row, in the order asked, and the totals. A WAITING or EXPIRED row gets a new link (48 hours) to the same address and the old link stops working, exactly as the resend route of its invitation does. Accepted rows are skipped and named (ALREADY_ACCEPTED); rows without an invitation are skipped (NOT_INVITED); ids that are not rows within the caller's reach are skipped (NOT_FOUND).", body = InvitationBulkResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn resend_invitations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiJson(input): ApiJson<InvitationBulkInput>,
) -> Result<ApiJson<InvitationBulkResult>, ApiError> {
    let action = InvitationAction::Resend;
    Ok(ApiJson(
        bulk(&state, principal, &meta, action, &input.ids, &[]).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/invitations/cancel",
    tag = "people",
    operation_id = "cancelInvitations",
    request_body = InvitationBulkInput,
    responses(
        (status = 200, description = "One result per chosen row, in the order asked, and the totals. The invitation of a WAITING or EXPIRED row is cancelled (its link stops working), exactly as the revoke / cancel route of its invitation does; for a draft this closes its pre-hire space. Accepted rows are skipped (ALREADY_ACCEPTED: a person who signed in is not cut off from here); rows without an invitation are skipped (NOT_INVITED); ids that are not rows within the caller's reach are skipped (NOT_FOUND).", body = InvitationBulkResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_invitations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiJson(input): ApiJson<InvitationBulkInput>,
) -> Result<ApiJson<InvitationBulkResult>, ApiError> {
    let action = InvitationAction::Cancel;
    Ok(ApiJson(
        bulk(&state, principal, &meta, action, &input.ids, &[]).await?,
    ))
}
