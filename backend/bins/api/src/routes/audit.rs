//! `/v1/audit/events`: the audit log viewer (spec §4: filter by actor / entity / date), newest
//! first, cursor-paginated. Needs an authenticated caller and `platform.audit.read`.

use access::Caller;
use audit::{AuditEventPage, AuditFilter};
use axum::extract::State;
use kernel::{AppError, PageRequest, Timestamp};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::Authenticated;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::AppState;

/// Filters and paging of the audit log. Every filter is optional.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AuditEventQuery {
    /// Only events of this user.
    pub actor_user_id: Option<Uuid>,
    /// Only events about this kind of record, e.g. `legal_entity`.
    pub entity_type: Option<String>,
    /// Only events about this record.
    pub entity_id: Option<Uuid>,
    /// Only this action, e.g. `tenancy.setting.update`.
    pub action: Option<String>,
    /// Events at or after this instant.
    #[param(value_type = Option<Timestamp>)]
    pub from: Option<Timestamp>,
    /// Events before this instant.
    #[param(value_type = Option<Timestamp>)]
    pub to: Option<Timestamp>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/audit/events",
    tag = "audit",
    operation_id = "listAuditEvents",
    params(AuditEventQuery),
    responses(
        (status = 200, description = "A page of audit events, newest first.", body = AuditEventPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_audit_events(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AuditEventQuery>,
) -> Result<ApiJson<AuditEventPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = AuditFilter {
        actor_user_id: query.actor_user_id,
        entity_type: query.entity_type,
        entity_id: query.entity_id,
        action: query.action,
        from: query.from,
        to: query.to,
    };
    let caller = Caller {
        principal,
        access: state.access.as_ref(),
    };
    let mut events =
        approvals::audit_view::list(&super::approvals::engine(&state), &caller, &filter, &page)
            .await?;
    with_employees(&state, &caller, &mut events).await?;
    Ok(ApiJson(events))
}

/// T-0140 (roles change log): the acting user's employee record and, for a role assignment
/// change, the employee whose roles changed — only for callers who may also read roles
/// (`platform.role.read`, company-wide). Everyone else keeps ids only.
async fn with_employees(
    state: &AppState,
    caller: &Caller<'_>,
    events: &mut AuditEventPage,
) -> Result<(), ApiError> {
    if events.items.is_empty() {
        return Ok(());
    }
    let mut tx = state
        .database
        .begin_tenant(&caller.principal.tenant)
        .await
        .map_err(AppError::from)?;
    let roles = caller
        .access
        .grants(&mut tx, &caller.principal, access::ROLE_READ)
        .await?;
    if !roles.has_all() {
        tx.commit().await.map_err(AppError::from)?;
        return Ok(());
    }
    let users: Vec<Uuid> = events
        .items
        .iter()
        .filter_map(|event| event.actor_user_id)
        .collect();
    let subjects: Vec<Uuid> = events.items.iter().filter_map(subject_membership).collect();
    let actors = people::insights::refs_by_user(&mut tx, &users).await?;
    let subject_names =
        people::insights::refs_by_employee_or_membership(&mut tx, &subjects).await?;
    tx.commit().await.map_err(AppError::from)?;
    for event in &mut events.items {
        event.actor_employee = event.actor_user_id.and_then(|id| actors.get(&id).cloned());
        event.subject_employee =
            subject_membership(event).and_then(|id| subject_names.get(&id).cloned());
    }
    Ok(())
}

/// The membership whose roles a `membership_role` event changed (from its after / before data).
fn subject_membership(event: &audit::AuditEventView) -> Option<Uuid> {
    if event.entity_type != "membership_role" {
        return None;
    }
    [&event.after, &event.before]
        .into_iter()
        .flatten()
        .find_map(|data| data.get("membership_id")?.as_str()?.parse().ok())
}
